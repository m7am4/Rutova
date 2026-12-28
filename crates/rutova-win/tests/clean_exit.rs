//! Rutova used to crash while closing:

use std::process::Command;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleBitmap, CreateCompatibleDC, GetDC, SelectObject,
};

const CHILD: &str = "RUTOVA_CLEAN_EXIT_CHILD";

fn draw_with_shared_target() {
    let (_factory, _text, target, brush, _generation) =
        rutova_win::d2d_shared::acquire().expect("software Direct2D");
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, 1200, 800);
        SelectObject(dc, bitmap.into());
        let bounds = RECT {
            left: 0,
            top: 0,
            right: 1200,
            bottom: 800,
        };
        target.BindDC(dc, &bounds).expect("bind");
        target.BeginDraw();
        for i in 0..200 {
            let i = i as f32;
            target.FillRectangle(
                &D2D_RECT_F {
                    left: i,
                    top: i,
                    right: 1000.0 + i,
                    bottom: 500.0 + i,
                },
                &brush,
            );
        }
        target.EndDraw(None, None).expect("draw");
    }
}

#[test]
fn closing_after_drawing_does_not_crash() {
    if std::env::var_os(CHILD).is_some() {
        draw_with_shared_target();
        rutova_win::exit_process(0);
    }
    for run in 0..5 {
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "closing_after_drawing_does_not_crash"])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(0), "run {run} ended with {status}");
    }
}
