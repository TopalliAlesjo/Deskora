//! JPEG areas, decoded on several threads while the next ones are still arriving.
use super::{
    screen::{Area, Screen},
    wire::err,
};
use eframe::egui::Color32;
use std::{
    collections::VecDeque,
    io::{self, Cursor},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread,
};
use zune_jpeg::{
    JpegDecoder,
    zune_core::{colorspace::ColorSpace, options::DecoderOptions},
};

type Pixels = io::Result<Vec<Color32>>;
struct Job {
    data: Vec<u8>,
    w: usize,
    h: usize,
    done: Sender<Pixels>,
}

/// Areas are independent, but they must reach the screen in the order chosen by the server:
/// whoever reads or writes an area still waiting here calls `commit` first.
#[derive(Default)]
pub(super) struct JpegQueue {
    /// The threads start with the first image and end when this is dropped.
    jobs: Option<Sender<Job>>,
    waiting: VecDeque<(Area, Receiver<Pixels>)>,
    pixels: usize,
    bytes: usize,
}
impl JpegQueue {
    /// A 5K screen in the smallest areas in use, 128 × 128, takes about 900.
    const MAX_WAITING: usize = 1024;
    /// A screen compressed so little would be faster to send without JPEG.
    const MAX_BYTES: usize = 32 * 1024 * 1024;

    pub fn push(&mut self, area: Area, data: Vec<u8>, screen: &mut Screen) -> io::Result<()> {
        // Whatever the server sends, the memory in use stays limited: one screen of pixels at
        // most, in a limited number of images.
        if self.pixels + area.pixels() > screen.w * screen.h
            || self.bytes + data.len() > Self::MAX_BYTES
            || self.waiting.len() == Self::MAX_WAITING
        {
            self.commit(screen)?;
        }
        self.pixels += area.pixels();
        self.bytes += data.len();
        let (done, result) = mpsc::channel();
        let job = Job {
            data,
            w: area.w,
            h: area.h,
            done,
        };
        self.jobs
            .get_or_insert_with(start_threads)
            .send(job)
            .map_err(|_| err("Decodifica JPEG interrotta"))?;
        self.waiting.push_back((area, result));
        Ok(())
    }
    pub fn intersects(&self, area: &Area) -> bool {
        self.waiting.iter().any(|(a, _)| a.intersects(area))
    }
    /// Waits for every image and puts it on the screen.
    pub fn commit(&mut self, screen: &mut Screen) -> io::Result<()> {
        (self.pixels, self.bytes) = (0, 0);
        for (area, result) in self.waiting.drain(..) {
            let pixels = result
                .recv()
                .map_err(|_| err("Decodifica JPEG interrotta"))??;
            screen.write(area, &pixels);
        }
        Ok(())
    }
}

fn start_threads() -> Sender<Job> {
    let (jobs, queue) = mpsc::channel::<Job>();
    let queue = Arc::new(Mutex::new(queue));
    let threads = thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 8));
    for _ in 0..threads {
        let queue = queue.clone();
        thread::spawn(move || {
            loop {
                let job = super::lock(&queue).recv();
                let Ok(Job { data, w, h, done }) = job else {
                    break;
                };
                let _ = done.send(decode(data, w, h));
            }
        });
    }
    jobs
}

fn decode(data: Vec<u8>, w: usize, h: usize) -> Pixels {
    let invalid = |_| err("Immagine JPEG non valida");
    let options = DecoderOptions::default()
        .set_max_width(w)
        .set_max_height(h)
        .jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut jpeg = JpegDecoder::new_with_options(Cursor::new(data), options);
    // The size is known before any memory is reserved for the pixels.
    jpeg.decode_headers().map_err(invalid)?;
    if jpeg.dimensions() != Some((w, h)) {
        return Err(err("Dimensioni JPEG errate"));
    }
    let rgb = jpeg.decode().map_err(invalid)?;
    if rgb.len() != w * h * 3 {
        return Err(err("Formato JPEG non supportato"));
    }
    let pixels = rgb.as_chunks::<3>().0.iter();
    Ok(pixels
        .map(|p| Color32::from_rgb(p[0], p[1], p[2]))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_images_are_limited_by_number_and_size() {
        let mut screen = Screen::new(100, 100);
        // Not images: they fail as soon as somebody waits for them.
        let mut queue = JpegQueue::default();
        for i in 0..JpegQueue::MAX_WAITING {
            let area = Area::new(i % 100, i / 100, 1, 1);
            queue.push(area, vec![0], &mut screen).unwrap();
        }
        let area = Area::new(99, 99, 1, 1);
        assert!(queue.push(area, vec![0], &mut screen).is_err());

        let mut queue = JpegQueue::default();
        let large = || vec![0; JpegQueue::MAX_BYTES / 2 + 1];
        queue.push(area, large(), &mut screen).unwrap();
        assert!(queue.push(area, large(), &mut screen).is_err());
    }
}
