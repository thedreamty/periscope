use gtk4::prelude::*;
use qrcode::{Color, QrCode};
use std::time::{SystemTime, UNIX_EPOCH};

/// Generate a unique Wireless Debugging QR pairing payload (`WIFI:T:ADB;S:...;P:...;;`).
pub fn generate_pairing_credentials() -> (String, String, String) {
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(42);
    let service = format!("periscope-{:x}", (seed & 0xFFFF_FFFF) as u32);
    let password = format!("{:06}", ((seed >> 16) ^ seed) % 1_000_000);
    let payload = format!("WIFI:T:ADB;S:{service};P:{password};;");
    (service, password, payload)
}

/// Build a crisp pixel-aligned GTK `DrawingArea` rendering the given QR payload.
pub fn build_qr_widget(payload: &str, size_px: i32) -> gtk4::DrawingArea {
    let code = QrCode::new(payload.as_bytes()).expect("valid QR payload");
    let width = code.width();
    let colors: Vec<bool> = code
        .into_colors()
        .into_iter()
        .map(|c| c == Color::Dark)
        .collect();

    let area = gtk4::DrawingArea::builder()
        .content_width(size_px)
        .content_height(size_px)
        .halign(gtk4::Align::Center)
        .valign(gtk4::Align::Center)
        .build();

    area.set_draw_func(move |_area, cr, draw_w, draw_h| {
        let side = draw_w.min(draw_h) as f64;
        let quiet = 3.0;
        let modules = width as f64 + quiet * 2.0;
        let cell = side / modules;
        let offset_x = (draw_w as f64 - side) * 0.5;
        let offset_y = (draw_h as f64 - side) * 0.5;

        // Crisp white card background.
        cr.set_source_rgb(1.0, 1.0, 1.0);
        let _ = cr.paint();

        cr.set_source_rgb(0.08, 0.08, 0.1);
        for row in 0..width {
            for col in 0..width {
                if colors[row * width + col] {
                    let x = offset_x + (col as f64 + quiet) * cell;
                    let y = offset_y + (row as f64 + quiet) * cell;
                    cr.rectangle(x, y, cell + 0.35, cell + 0.35);
                }
            }
        }
        let _ = cr.fill();
    });

    area
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_adb_qr_format() {
        let (service, password, payload) = generate_pairing_credentials();
        assert!(service.starts_with("periscope-"));
        assert_eq!(password.len(), 6);
        assert_eq!(payload, format!("WIFI:T:ADB;S:{service};P:{password};;"));
        assert!(QrCode::new(payload.as_bytes()).is_ok());
    }
}
