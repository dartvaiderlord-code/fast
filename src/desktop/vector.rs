use std::{io, ptr};
use windows::Win32::{
    Foundation::{COLORREF, RECT},
    Graphics::{
        Gdi::HDC,
        GdiPlus::{
            self, FillModeWinding, GdipAddPathArc, GdipAddPathBezier, GdipAddPathEllipse,
            GdipAddPathLine2, GdipClosePathFigure, GdipCreateFromHDC, GdipCreateLineBrush,
            GdipCreatePath, GdipCreatePen1, GdipCreateSolidFill, GdipDeleteBrush,
            GdipDeleteGraphics, GdipDeletePath, GdipDeletePen, GdipDrawPath, GdipFillPath,
            GdipSetPenEndCap, GdipSetPenLineJoin, GdipSetPenStartCap, GdipSetPixelOffsetMode,
            GdipSetSmoothingMode, GdipStartPathFigure, GdiplusShutdown, GdiplusStartup,
            GdiplusStartupInput, GpGraphics, GpPath, LineCapRound, LineJoinRound,
            PixelOffsetModeHalf, PointF, SmoothingModeAntiAlias8x8, UnitPixel, WrapModeTile,
        },
    },
};

pub struct Runtime(usize);

impl Runtime {
    pub fn start() -> io::Result<Self> {
        let mut token = 0;
        let config = GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        let status = unsafe { GdiplusStartup(&mut token, &config, ptr::null_mut()) };
        if status == GdiPlus::Ok {
            Ok(Self(token))
        } else {
            Err(io::Error::other(format!(
                "Не удалось запустить GDI+: {}",
                status.0
            )))
        }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe {
            GdiplusShutdown(self.0);
        }
    }
}

pub struct Surface(*mut GpGraphics);

impl Surface {
    pub fn from_dc(dc: HDC) -> Option<Self> {
        let mut graphics = ptr::null_mut();
        unsafe {
            if GdipCreateFromHDC(dc, &mut graphics) != GdiPlus::Ok {
                return None;
            }
            GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias8x8);
            GdipSetPixelOffsetMode(graphics, PixelOffsetModeHalf);
        }
        Some(Self(graphics))
    }

    pub fn rounded(&self, rect: RECT, radius: f32, color: COLORREF, outline: Option<COLORREF>) {
        if rect.left >= rect.right || rect.top >= rect.bottom {
            return;
        }
        let inset = if outline.is_some() { 0.5 } else { 0.0 };
        let x = rect.left as f32 + inset;
        let y = rect.top as f32 + inset;
        let w = (rect.right - rect.left) as f32 - 2.0 * inset;
        let h = (rect.bottom - rect.top) as f32 - 2.0 * inset;
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let diameter = 2.0 * radius.min(w.min(h) / 2.0);
        let Some(path) = Path::new() else { return };
        path.arc(x, y, diameter, diameter, 180.0, 90.0);
        path.arc(x + w - diameter, y, diameter, diameter, 270.0, 90.0);
        path.arc(
            x + w - diameter,
            y + h - diameter,
            diameter,
            diameter,
            0.0,
            90.0,
        );
        path.arc(x, y + h - diameter, diameter, diameter, 90.0, 90.0);
        path.close();
        self.fill(&path, argb(color));
        if let Some(outline) = outline {
            self.stroke(&path, outline, 1.0);
        }
    }

    pub fn glyph(&self, rect: RECT, glyph: Glyph, ink: COLORREF, size: f32) {
        let scale = size / 24.0;
        let cx = (rect.left + rect.right) as f32 * 0.5;
        let cy = (rect.top + rect.bottom) as f32 * 0.5;
        let point = |x: f32, y: f32| PointF {
            X: cx + (x - 12.0) * scale,
            Y: cy + (y - 12.0) * scale,
        };
        let px = |x: f32| point(x, 0.0).X;
        let py = |y: f32| point(0.0, y).Y;
        let Some(path) = Path::new() else { return };
        let line = |points: &[(f32, f32)]| {
            let mut scaled = [PointF::default(); 8];
            for (out, &(x, y)) in scaled.iter_mut().zip(points) {
                *out = point(x, y);
            }
            path.lines(&scaled[..points.len()]);
        };
        match glyph {
            Glyph::Back => {
                line(&[(19.0, 12.0), (5.0, 12.0)]);
                line(&[(12.0, 19.0), (5.0, 12.0), (12.0, 5.0)]);
            }
            Glyph::Forward => {
                line(&[(5.0, 12.0), (19.0, 12.0)]);
                line(&[(12.0, 5.0), (19.0, 12.0), (12.0, 19.0)]);
            }
            Glyph::Home => {
                line(&[(3.0, 10.75), (12.0, 3.5), (21.0, 10.75)]);
                line(&[
                    (5.5, 8.75),
                    (5.5, 20.0),
                    (10.0, 20.0),
                    (10.0, 14.0),
                    (14.0, 14.0),
                    (14.0, 20.0),
                    (18.5, 20.0),
                    (18.5, 8.75),
                ]);
            }
            Glyph::Reload => {
                path.arc(px(4.2), py(4.2), 15.6 * scale, 15.6 * scale, -33.0, -292.0);
                line(&[(18.55, 3.0), (18.55, 7.75), (13.8, 7.75)]);
            }
            Glyph::Plus => {
                line(&[(5.0, 12.0), (19.0, 12.0)]);
                line(&[(12.0, 5.0), (12.0, 19.0)]);
            }
            Glyph::Close => {
                line(&[(6.0, 6.0), (18.0, 18.0)]);
                line(&[(18.0, 6.0), (6.0, 18.0)]);
            }
            Glyph::Menu => {
                for y in [5.5, 12.0, 18.5] {
                    path.ellipse(px(10.55), py(y - 1.45), 2.9 * scale, 2.9 * scale);
                }
                self.fill(&path, argb(ink));
                return;
            }
            Glyph::Search => {
                path.ellipse(px(3.5), py(3.5), 12.75 * scale, 12.75 * scale);
                line(&[(14.5, 14.5), (20.5, 20.5)]);
            }
            Glyph::Grid => {
                for (x, y) in [(4.0, 4.0), (13.7, 4.0), (4.0, 13.7), (13.7, 13.7)] {
                    line(&[
                        (x, y),
                        (x + 6.3, y),
                        (x + 6.3, y + 6.3),
                        (x, y + 6.3),
                        (x, y),
                    ]);
                }
            }
            Glyph::Left => line(&[(14.5, 5.0), (7.5, 12.0), (14.5, 19.0)]),
            Glyph::Right => line(&[(9.5, 5.0), (16.5, 12.0), (9.5, 19.0)]),
        }
        self.stroke(&path, ink, 1.8 * scale);
    }

    pub fn brand(&self, rect: RECT) {
        // Bézier contours fitted to the supplied 1254 × 1254 Rusty logo.
        // The view box ends at the blue badge, leaving the outer white area transparent.
        let scale = ((rect.right - rect.left) as f32 / 1154.0)
            .min((rect.bottom - rect.top) as f32 / 1138.0);
        let x_offset = (rect.left + rect.right) as f32 * 0.5;
        let y_offset = (rect.top + rect.bottom) as f32 * 0.5;
        let point = |[x, y]: [f32; 2]| PointF {
            X: x_offset + (x - 627.0) * scale,
            Y: y_offset + (y - 629.5) * scale,
        };
        let Some(badge) = Path::new() else { return };
        let badge_curve = |segment: [[f32; 2]; 4]| badge.bezier(segment.map(point));
        badge_curve([[320.0, 60.5], [154.3, 60.5], [50.0, 181.3], [50.0, 331.0]]);
        badge_curve([
            [50.0, 928.0],
            [50.0, 1077.7],
            [154.3, 1198.5],
            [320.0, 1198.5],
        ]);
        badge_curve([
            [934.0, 1198.5],
            [1099.7, 1198.5],
            [1204.0, 1077.7],
            [1204.0, 928.0],
        ]);
        badge_curve([
            [1204.0, 331.0],
            [1204.0, 181.3],
            [1099.7, 60.5],
            [934.0, 60.5],
        ]);
        badge.close();
        self.fill(&badge, 0xff00b3fd);

        let left = [
            [
                [627.0, 393.3],
                [606.95, 393.3],
                [537.33, 395.25],
                [468.6, 420.2],
            ],
            [
                [468.6, 420.2],
                [418.31, 348.67],
                [314.84, 233.7],
                [282.6, 233.7],
            ],
            [
                [282.6, 233.7],
                [227.0, 233.7],
                [210.02, 466.04],
                [228.6, 543.8],
            ],
            [
                [228.6, 543.8],
                [219.09, 555.93],
                [173.4, 622.97],
                [173.4, 713.0],
            ],
            [
                [173.4, 713.0],
                [173.4, 873.52],
                [339.1, 995.0],
                [627.0, 995.0],
            ],
        ];
        let Some(cat) = Path::new() else { return };
        for curve in left {
            cat.bezier(curve.map(point));
        }
        for mut curve in left.into_iter().rev() {
            curve.reverse();
            cat.bezier(curve.map(|[x, y]| point([1254.0 - x, y])));
        }
        cat.close();

        let mut gradient = ptr::null_mut();
        let start = point([627.0, 233.7]);
        let end = point([627.0, 995.0]);
        unsafe {
            if GdipCreateLineBrush(
                &start,
                &end,
                0xfffcfcfd,
                0xffedf0f6,
                WrapModeTile,
                &mut gradient,
            )
            .0 == 0
            {
                GdipFillPath(self.0, gradient.cast(), cat.0);
                GdipDeleteBrush(gradient.cast());
            } else {
                self.fill(&cat, 0xfff7f8fa);
            }
        }
    }

    fn fill(&self, path: &Path, color: u32) {
        let mut brush = ptr::null_mut();
        unsafe {
            if GdipCreateSolidFill(color, &mut brush) == GdiPlus::Ok {
                GdipFillPath(self.0, brush.cast(), path.0);
                GdipDeleteBrush(brush.cast());
            }
        }
    }

    fn stroke(&self, path: &Path, color: COLORREF, width: f32) {
        let mut pen = ptr::null_mut();
        unsafe {
            if GdipCreatePen1(argb(color), width, UnitPixel, &mut pen) == GdiPlus::Ok {
                GdipSetPenStartCap(pen, LineCapRound);
                GdipSetPenEndCap(pen, LineCapRound);
                GdipSetPenLineJoin(pen, LineJoinRound);
                GdipDrawPath(self.0, pen, path.0);
                GdipDeletePen(pen);
            }
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteGraphics(self.0);
        }
    }
}

struct Path(*mut GpPath);

impl Path {
    fn new() -> Option<Self> {
        let mut path = ptr::null_mut();
        (unsafe { GdipCreatePath(FillModeWinding, &mut path) }.0 == 0).then_some(Self(path))
    }

    fn arc(&self, x: f32, y: f32, width: f32, height: f32, start: f32, sweep: f32) {
        unsafe {
            GdipAddPathArc(self.0, x, y, width, height, start, sweep);
        }
    }

    fn ellipse(&self, x: f32, y: f32, width: f32, height: f32) {
        unsafe {
            GdipAddPathEllipse(self.0, x, y, width, height);
        }
    }

    fn bezier(&self, [a, b, c, d]: [PointF; 4]) {
        unsafe {
            GdipAddPathBezier(self.0, a.X, a.Y, b.X, b.Y, c.X, c.Y, d.X, d.Y);
        }
    }

    fn lines(&self, points: &[PointF]) {
        unsafe {
            GdipStartPathFigure(self.0);
            GdipAddPathLine2(self.0, points.as_ptr(), points.len() as i32);
        }
    }

    fn close(&self) {
        unsafe {
            GdipClosePathFigure(self.0);
        }
    }
}

impl Drop for Path {
    fn drop(&mut self) {
        unsafe {
            GdipDeletePath(self.0);
        }
    }
}

fn argb(color: COLORREF) -> u32 {
    let color = color.0;
    0xff000000 | (color & 0xff) << 16 | color & 0xff00 | (color >> 16) & 0xff
}

#[derive(Clone, Copy)]
pub enum Glyph {
    Back,
    Forward,
    Home,
    Reload,
    Plus,
    Close,
    Menu,
    Search,
    Grid,
    Left,
    Right,
}
