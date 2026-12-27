//! Connection threads and their link with the interface.
use super::{
    Command, Failure, FailureKind, Options, Shared, decoder::Decoder, handshake::handshake, lock,
    messages::request,
};
use eframe::egui;
use std::{
    io::{self, BufReader, Write},
    net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};

pub struct Session {
    pub state: Arc<Mutex<Shared>>,
    pub tx: Sender<Command>,
    cancel: Arc<AtomicBool>,
    socket: Arc<Mutex<Option<TcpStream>>>,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
    }
}
impl Session {
    pub fn start(options: Options, ctx: egui::Context) -> Self {
        let state = Arc::new(Mutex::new(Shared {
            status: if options.listen {
                "In attesa del computer…".into()
            } else {
                "Connessione in corso…".into()
            },
            ..Default::default()
        }));
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let socket = Arc::new(Mutex::new(None));
        let worker = Worker {
            options,
            state: state.clone(),
            tx: tx.clone(),
            cancel: cancel.clone(),
            socket: socket.clone(),
            ctx,
        };
        thread::spawn(move || {
            // A defect while decoding must end the session, not leave it frozen.
            let result = catch_unwind(AssertUnwindSafe(|| worker.run(rx)))
                .unwrap_or_else(|_| Err("Errore interno durante la sessione.".into()));
            worker.finish(result);
        });
        Self {
            state,
            tx,
            cancel,
            socket,
        }
    }
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        let _ = self.tx.send(Command::Stop);
        if let Some(s) = lock(&self.socket).take() {
            let _ = s.shutdown(Shutdown::Both);
        }
    }
    pub fn send(&self, data: Vec<u8>) {
        let _ = self.tx.send(Command::Bytes(data));
    }
}

/// The network side of a session, on its own thread.
struct Worker {
    options: Options,
    state: Arc<Mutex<Shared>>,
    tx: Sender<Command>,
    cancel: Arc<AtomicBool>,
    socket: Arc<Mutex<Option<TcpStream>>>,
    ctx: egui::Context,
}
impl Worker {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    fn run(&self, commands: Receiver<Command>) -> Result<(), Failure> {
        let stream = if self.options.listen {
            self.accept()?
        } else {
            self.connect()?
        };
        let Some(stream) = stream else {
            return Ok(());
        };
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(Duration::from_secs(15)))?;
        stream.set_write_timeout(Some(Duration::from_secs(6)))?;
        // A still screen sends nothing: only probes tell it from a network that went away.
        // Without them the session still works, so an error here is not fatal.
        let _ = keep_alive(&stream);
        *lock(&self.socket) = Some(stream.try_clone()?);
        if self.cancelled() {
            let _ = stream.shutdown(Shutdown::Both);
            return Ok(());
        }
        let mut writer = stream.try_clone()?;
        let mut reader = BufReader::with_capacity(256 * 1024, stream);
        let (w, h, name) =
            handshake(&mut reader, &mut writer, &self.options).map_err(handshake_failure)?;
        reader.get_ref().set_read_timeout(None)?;
        let mut decoder = Decoder::new(w, h)?.with_max_side(self.options.max_side);
        {
            let mut s = lock(&self.state);
            s.connected = true;
            s.name = name;
            s.width = w;
            s.height = h;
            s.status = "Connesso".into();
        }
        self.ctx.request_repaint();
        thread::spawn(move || write_commands(writer, commands));
        let _ = self
            .tx
            .send(Command::Bytes(request(w as u16, h as u16, false)));
        while !self.cancelled() {
            decoder
                .message(
                    &mut reader,
                    &self.state,
                    &self.tx,
                    &self.ctx,
                    self.options.clipboard,
                )
                .map_err(|e| {
                    Failure::new(
                        FailureKind::Interrupted,
                        format!("Connessione interrotta: {e}"),
                    )
                })?;
        }
        Ok(())
    }
    /// Waits for the remote computer; `None` when cancelled.
    fn accept(&self) -> Result<Option<TcpStream>, Failure> {
        let port = self.options.listen_port;
        let listener = TcpListener::bind(("0.0.0.0", port)).map_err(|e| {
            Failure::new(
                FailureKind::Listening,
                format!("Impossibile ascoltare sulla porta {port}: {e}"),
            )
        })?;
        listener.set_nonblocking(true)?;
        while !self.cancelled() {
            match listener.accept() {
                Ok((stream, _)) => {
                    // On Windows it inherits the non-blocking mode of the listener.
                    stream.set_nonblocking(false)?;
                    return Ok(Some(stream));
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(40));
                }
                Err(e) => return Err(e.into()),
            }
        }
        Ok(None)
    }
    /// Tries every address of the computer; `None` when cancelled.
    fn connect(&self) -> Result<Option<TcpStream>, Failure> {
        let addresses = (self.options.host.as_str(), self.options.port)
            .to_socket_addrs()
            .map_err(|_| "Indirizzo non trovato. Controlla il nome o l’IP del computer.")?;
        let mut last = String::new();
        for address in addresses {
            if self.cancelled() {
                return Ok(None);
            }
            match TcpStream::connect_timeout(&address, Duration::from_secs(6)) {
                Ok(stream) => return Ok(Some(stream)),
                Err(e) => last = e.to_string(),
            }
        }
        Err(Failure::new(
            FailureKind::Unreachable,
            format!("Il computer non risponde. Controlla indirizzo, server VNC e rete. {last}"),
        ))
    }
    fn finish(&self, result: Result<(), Failure>) {
        {
            let mut s = lock(&self.state);
            s.connected = false;
            if !self.cancelled() {
                s.failure = result.err();
            }
        }
        self.cancel.store(true, Ordering::Relaxed);
        let _ = self.tx.send(Command::Stop);
        if let Some(socket) = lock(&self.socket).take() {
            let _ = socket.shutdown(Shutdown::Both);
        }
        self.ctx.request_repaint();
    }
}

fn write_commands(mut writer: TcpStream, commands: Receiver<Command>) {
    let mut open = true;
    while open && let Ok(first) = commands.recv() {
        // Everything already waiting leaves in one packet.
        let mut data = Vec::new();
        for command in std::iter::once(first).chain(commands.try_iter()) {
            match command {
                Command::Bytes(bytes) => data.extend(bytes),
                Command::Refresh(w, h) => data.extend(request(w, h, false)),
                Command::Stop => {
                    open = false;
                    break;
                }
            }
        }
        open &= writer.write_all(&data).is_ok();
    }
    let _ = writer.shutdown(Shutdown::Both);
}

fn handshake_failure(error: io::Error) -> Failure {
    match error.kind() {
        io::ErrorKind::PermissionDenied => Failure::new(FailureKind::Rejected, error.to_string()),
        io::ErrorKind::UnexpectedEof
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionAborted => {
            "Il computer ha chiuso la connessione durante l’accesso.".into()
        }
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => {
            "Il computer non ha completato l’accesso in tempo.".into()
        }
        _ => error.into(),
    }
}

/// After 10 quiet seconds Windows probes the other side every 5; four misses end the session.
#[cfg(windows)]
pub(super) fn keep_alive(stream: &TcpStream) -> io::Result<()> {
    use std::os::windows::io::AsRawSocket;
    use windows_sys::Win32::Networking::WinSock::{
        IPPROTO_TCP, SO_KEEPALIVE, SOL_SOCKET, TCP_KEEPCNT, TCP_KEEPIDLE, TCP_KEEPINTVL, setsockopt,
    };
    for (level, option, value) in [
        (IPPROTO_TCP, TCP_KEEPIDLE, 10_u32),
        (IPPROTO_TCP, TCP_KEEPINTVL, 5),
        (IPPROTO_TCP, TCP_KEEPCNT, 4),
        (SOL_SOCKET, SO_KEEPALIVE, 1),
    ] {
        // SAFETY: the socket is open for the whole call, which reads one u32 from `value`.
        let result = unsafe {
            setsockopt(
                stream.as_raw_socket() as usize,
                level,
                option,
                (&raw const value).cast(),
                size_of::<u32>() as i32,
            )
        };
        if result != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}
#[cfg(not(windows))]
pub(super) fn keep_alive(_: &TcpStream) -> io::Result<()> {
    Ok(())
}
