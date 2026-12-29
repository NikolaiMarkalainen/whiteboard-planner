//! The whole board as a picture or a PDF, drawn without a window.

use std::io::{Cursor, Write as _};
use std::path::{Path, PathBuf};

use eframe::egui::{self, ColorImage, Pos2, RawInput, Rect, Vec2, ViewportId, vec2};
use eframe::egui_wgpu::{Renderer, RendererOptions, ScreenDescriptor};
use eframe::wgpu;

use crate::app::App;
use crate::board::{Board, Error};

/// Pixels along the longer side, at most.
const LONGEST: f32 = 6000.0;
/// Pixels per board unit, at most. Small boards needn't become huge pictures.
const SHARPEST: f32 = 3.0;
const PIXELS_PER_POINT: f32 = 2.0;

/// Writes a `.pdf`, or else a PNG.
pub fn export(board: &Board, path: &Path) -> Result<PathBuf, Error> {
    let image = draw(board)?;
    let [width, height] = image.resolution();
    let rgb = image.pixels().iter().flat_map(|p| [p.r(), p.g(), p.b()]);
    let rgb = image::RgbImage::from_raw(width as u32, height as u32, rgb.collect())
        .ok_or("the picture is incomplete")?;
    let mut bytes = Cursor::new(vec![]);
    let pdf = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    if pdf {
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 93);
        rgb.write_with_encoder(encoder)?;
        let page = pdf_page(bytes.get_ref(), width, height)?;
        std::fs::write(path, page)?;
    } else {
        rgb.write_to(&mut bytes, image::ImageFormat::Png)?;
        std::fs::write(path, bytes.get_ref())?;
    }
    Ok(path.to_owned())
}

fn draw(board: &Board) -> Result<ColorImage, Error> {
    let mut app = App::with_board(board.clone());
    let extent = app.extent().expand(16.0);
    let scale = (LONGEST / extent.size().max_elem()).min(SHARPEST);
    let size = (extent.size() * scale).ceil() / PIXELS_PER_POINT;
    let screen = Rect::from_min_size(Pos2::ZERO, size);
    let zoom = scale / PIXELS_PER_POINT;

    let mut camera = Camera::new()?;
    let ctx = egui::Context::default();
    // For emoji and other alphabets, as in the window.
    let fonts = egui_system_font_provider::SystemFontProvider::new();
    ctx.add_font_provider(std::sync::Arc::new(fonts));
    let mut shapes = vec![];
    // The first time around, letters and pictures are only being loaded.
    for time in 0..2 {
        let mut input = RawInput {
            screen_rect: Some(screen),
            time: Some(time as f64),
            max_texture_side: Some(camera.max_side()),
            ..Default::default()
        };
        if let Some(viewport) = input.viewports.get_mut(&ViewportId::ROOT) {
            viewport.native_pixels_per_point = Some(PIXELS_PER_POINT);
        }
        let output = ctx.run_ui(input, |ui| app.pose(ui, screen, extent.min, zoom));
        shapes = camera.load(output);
    }
    camera.shoot(&ctx, shapes, size, PIXELS_PER_POINT)
}

/// Draws egui's output into an image instead of a window.
pub struct Camera {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
}

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

impl Camera {
    pub fn new() -> Result<Self, Error> {
        let instance = wgpu::InstanceDescriptor::new_without_display_handle();
        let instance = wgpu::Instance::new(instance);
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))?;
        let descriptor = wgpu::DeviceDescriptor {
            required_limits: adapter.limits(),
            ..Default::default()
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&descriptor))?;
        let renderer = Renderer::new(&device, FORMAT, RendererOptions::default());
        Ok(Self {
            device,
            queue,
            renderer,
        })
    }

    fn max_side(&self) -> usize {
        self.device.limits().max_texture_dimension_2d as usize
    }

    /// Takes in the letters and pictures of a frame, and returns its shapes.
    pub fn load(&mut self, mut output: egui::FullOutput) -> Vec<egui::epaint::ClippedShape> {
        for (id, deltas) in output.textures_delta.set.drain() {
            for delta in &deltas {
                self.renderer
                    .update_texture(&self.device, &self.queue, id, delta);
            }
        }
        output.textures_delta.clear();
        output.shapes
    }

    /// `size` is in points.
    pub fn shoot(
        &mut self,
        ctx: &egui::Context,
        shapes: Vec<egui::epaint::ClippedShape>,
        size: Vec2,
        pixels_per_point: f32,
    ) -> Result<ColorImage, Error> {
        let (device, queue, renderer) = (&self.device, &self.queue, &mut self.renderer);
        let shapes = ctx.tessellate(shapes, pixels_per_point);
        let pixels = (size * pixels_per_point).round();
        let size = [pixels.x as u32, pixels.y as u32];
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        // Rows have to start at multiples of 256 bytes.
        let row = (size[0] * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: row as u64 * size[1] as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        let descriptor = ScreenDescriptor {
            size_in_pixels: size,
            pixels_per_point,
        };
        renderer.update_buffers(device, queue, &mut encoder, &shapes, &descriptor);
        {
            let view = texture.create_view(&Default::default());
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            renderer.render(&mut pass.forget_lifetime(), &shapes, &descriptor);
        }
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| _ = tx.send(result));
        device.poll(wgpu::PollType::wait_indefinitely())?;
        rx.recv()??;
        let data = buffer.slice(..).get_mapped_range()?;
        let rows = data.chunks_exact(row as usize);
        let pixels = rows.flat_map(|r| r[..size[0] as usize * 4].chunks_exact(4));
        let pixels = pixels.map(|p| egui::Color32::from_rgb(p[0], p[1], p[2]));
        Ok(ColorImage::new(size.map(|s| s as usize), pixels.collect()))
    }
}

/// A PDF with one page that is all picture, as long as an A4 page.
fn pdf_page(jpeg: &[u8], width: usize, height: usize) -> Result<Vec<u8>, Error> {
    let size = vec2(width as f32, height as f32);
    let page: Vec2 = size * (842.0 / size.max_elem());
    let draw = format!("q {} 0 0 {} 0 0 cm /Board Do Q", page.x, page.y);
    let image = format!(
        "<< /Type /XObject /Subtype /Image /Width {width} /Height {height} \
         /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
        jpeg.len()
    );
    let objects: [Vec<u8>; 5] = [
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Contents 4 0 R \
             /Resources << /XObject << /Board 5 0 R >> >> >>",
            page.x, page.y
        )
        .into_bytes(),
        format!("<< /Length {} >>\nstream\n{draw}\nendstream", draw.len()).into_bytes(),
        [image.as_bytes(), jpeg, b"\nendstream"].concat(),
    ];
    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut starts = vec![];
    for (i, object) in objects.iter().enumerate() {
        starts.push(out.len());
        write!(out, "{} 0 obj\n", i + 1)?;
        out.extend(object);
        out.extend(b"\nendobj\n");
    }
    let table = out.len();
    write!(out, "xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1)?;
    for start in starts {
        write!(out, "{start:010} 00000 n \n")?;
    }
    write!(
        out,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n",
        objects.len() + 1
    )?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_table_points_at_its_objects() {
        let pdf = pdf_page(b"not really a picture", 200, 100).unwrap();
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/MediaBox [0 0 842 421]"), "{text}");
        let find = |needle: &[u8]| pdf.windows(needle.len()).position(|w| w == needle);
        let table = find(b"xref\n").unwrap();
        assert!(text.contains(&format!("startxref\n{table}\n")));
        for i in 1..=5 {
            let at = find(format!("{i} 0 obj\n").as_bytes()).unwrap();
            assert!(find(format!("{at:010} 00000 n").as_bytes()).is_some());
        }
    }
}
