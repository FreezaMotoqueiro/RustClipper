//! Ícones de traço próprios, desenhados em tempo real: nítidos em qualquer
//! escala e sem arquivos extras.

use eframe::egui::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Icon {
    Capture,
    Replay,
    Gallery,
    Games,
    Settings,
    Play,
    Pause,
    Previous,
    Next,
    Loop,
    Volume,
    Muted,
    Fullscreen,
    Refresh,
    Close,
    Lock,
    Record,
    Stop,
    Camera,
    Window,
    Region,
    Monitors,
    Microphone,
    MicrophoneOff,
    Info,
    More,
    Chevron,
    ChevronUp,
    ChevronRight,
    Bell,
    Clips,
    Mixer,
    Fps,
    Codec,
    Chip,
    Signal,
    Disk,
    Folder,
    Plus,
    Star,
    List,
    Eye,
    EyeOff,
    Expand,
    Restore,
    Warning,
    Check,
}

/// Ícones de traço, desenhados em uma grade de 18 pontos.
pub fn icon(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width() / 18.0;
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * s;
    let st = Stroke::new(1.5 * s, color);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|(x, y)| at(*x, *y)).collect(), st));
    };
    let frame = |x0: f32, y0: f32, x1: f32, y1: f32| {
        p.rect_stroke(Rect::from_min_max(at(x0, y0), at(x1, y1)), 2.0 * s, st, StrokeKind::Middle);
    };
    let arc = |cx: f32, cy: f32, r: f32, a: f32, b: f32| {
        let pts = (0..=20)
            .map(|i| a + (b - a) * i as f32 / 20.0)
            .map(|t| at(cx + r * t.to_radians().cos(), cy + r * t.to_radians().sin()))
            .collect();
        p.add(Shape::line(pts, st));
    };
    let fill = |pts: &[(f32, f32)]| {
        let pts = pts.iter().map(|(x, y)| at(*x, *y)).collect();
        p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
    };
    match icon {
        Icon::Capture => {
            frame(1.5, 3.0, 16.5, 12.5);
            line(&[(6.0, 15.8), (12.0, 15.8)]);
            p.circle_filled(at(9.0, 7.75), 2.0 * s, color);
        }
        Icon::Replay => {
            arc(9.0, 9.5, 6.5, -150.0, 150.0);
            line(&[(1.8, 3.2), (3.3, 6.6), (7.0, 5.8)]);
            line(&[(9.0, 5.8), (9.0, 9.8), (11.8, 11.2)]);
        }
        Icon::Gallery => {
            for (x, y) in [(2.0, 2.0), (10.3, 2.0), (2.0, 10.3), (10.3, 10.3)] {
                frame(x, y, x + 5.7, y + 5.7);
            }
        }
        Icon::Games => {
            frame(1.5, 5.0, 16.5, 14.0);
            line(&[(5.0, 9.5), (8.4, 9.5)]);
            line(&[(6.7, 7.8), (6.7, 11.2)]);
            p.circle_filled(at(11.2, 10.6), 1.1 * s, color);
            p.circle_filled(at(13.4, 8.4), 1.1 * s, color);
        }
        Icon::Settings => {
            let teeth = 8;
            let mut pts = vec![];
            for i in 0..teeth {
                let mid = i as f32 * 360.0 / teeth as f32;
                for (d, r) in [(-15.0, 5.9), (-9.0, 7.9), (9.0, 7.9), (15.0, 5.9)] {
                    let t = (mid + d as f32).to_radians();
                    pts.push(at(9.0 + r * t.cos(), 9.0 + r * t.sin()));
                }
            }
            p.add(Shape::closed_line(pts, st));
            p.circle_stroke(at(9.0, 9.0), 2.7 * s, st);
        }
        Icon::Play => fill(&[(5.0, 2.5), (15.5, 9.0), (5.0, 15.5)]),
        Icon::Pause => {
            fill(&[(4.0, 3.0), (7.5, 3.0), (7.5, 15.0), (4.0, 15.0)]);
            fill(&[(10.5, 3.0), (14.0, 3.0), (14.0, 15.0), (10.5, 15.0)]);
        }
        Icon::Previous => {
            fill(&[(13.0, 3.5), (13.0, 14.5), (5.5, 9.0)]);
            line(&[(4.0, 3.5), (4.0, 14.5)]);
        }
        Icon::Next => {
            fill(&[(5.0, 3.5), (12.5, 9.0), (5.0, 14.5)]);
            line(&[(14.0, 3.5), (14.0, 14.5)]);
        }
        Icon::Loop => {
            line(&[(2.5, 9.0), (2.5, 5.0), (13.5, 5.0)]);
            line(&[(15.5, 9.0), (15.5, 13.0), (4.5, 13.0)]);
            fill(&[(12.5, 2.0), (16.0, 5.0), (12.5, 8.0)]);
            fill(&[(5.5, 10.0), (2.0, 13.0), (5.5, 16.0)]);
        }
        Icon::Volume | Icon::Muted => {
            fill(&[(1.5, 6.5), (4.5, 6.5), (4.5, 11.5), (1.5, 11.5)]);
            fill(&[(4.5, 6.5), (8.5, 2.8), (8.5, 15.2), (4.5, 11.5)]);
            if icon == Icon::Muted {
                line(&[(11.5, 6.5), (16.5, 11.5)]);
                line(&[(16.5, 6.5), (11.5, 11.5)]);
            } else {
                arc(8.5, 9.0, 3.6, -45.0, 45.0);
                arc(8.5, 9.0, 7.0, -45.0, 45.0);
            }
        }
        Icon::Fullscreen => {
            for (x, y, dx, dy) in [
                (2.5, 2.5, 4.0, 4.0),
                (15.5, 2.5, -4.0, 4.0),
                (2.5, 15.5, 4.0, -4.0),
                (15.5, 15.5, -4.0, -4.0),
            ] {
                line(&[(x + dx, y), (x, y), (x, y + dy)]);
            }
        }
        Icon::Refresh => {
            arc(9.0, 9.0, 6.2, -20.0, 280.0);
            fill(&[(9.0, 0.2), (13.6, 2.9), (9.0, 5.6)]);
        }
        Icon::Close => {
            line(&[(4.5, 4.5), (13.5, 13.5)]);
            line(&[(13.5, 4.5), (4.5, 13.5)]);
        }
        Icon::Lock => {
            fill(&[(3.5, 8.0), (14.5, 8.0), (14.5, 16.0), (3.5, 16.0)]);
            arc(9.0, 7.0, 3.6, -180.0, 0.0);
        }
        Icon::Record => {
            p.circle_stroke(at(9.0, 9.0), 7.2 * s, st);
            p.circle_filled(at(9.0, 9.0), 3.9 * s, color);
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_min_max(at(3.5, 3.5), at(14.5, 14.5)), 1.0 * s, color);
        }
        Icon::Camera => {
            line(&[
                (1.5, 5.5),
                (5.2, 5.5),
                (6.6, 3.0),
                (11.4, 3.0),
                (12.8, 5.5),
                (16.5, 5.5),
                (16.5, 15.0),
                (1.5, 15.0),
                (1.5, 5.5),
            ]);
            p.circle_stroke(at(9.0, 9.9), 2.9 * s, st);
        }
        Icon::Window => {
            frame(2.0, 3.0, 16.0, 15.0);
            line(&[(2.0, 6.4), (16.0, 6.4)]);
        }
        Icon::Region => {
            for (x, y, dx, dy) in [
                (2.5, 2.5, 1.0, 1.0),
                (15.5, 2.5, -1.0, 1.0),
                (2.5, 15.5, 1.0, -1.0),
                (15.5, 15.5, -1.0, -1.0),
            ] {
                line(&[(x + dx * 3.0, y), (x, y), (x, y + dy * 3.0)]);
            }
            for d in [7.6, 10.4] {
                let (a, b) = (d - 0.7, d + 0.7);
                line(&[(a, 2.5), (b, 2.5)]);
                line(&[(a, 15.5), (b, 15.5)]);
                line(&[(2.5, a), (2.5, b)]);
                line(&[(15.5, a), (15.5, b)]);
            }
        }
        Icon::Monitors => {
            line(&[(5.0, 3.0), (16.5, 3.0), (16.5, 10.5)]);
            frame(1.5, 5.8, 13.0, 13.2);
            line(&[(5.0, 15.8), (9.5, 15.8)]);
        }
        Icon::Microphone | Icon::MicrophoneOff => {
            p.rect_stroke(Rect::from_min_max(at(6.4, 1.6), at(11.6, 10.4)), 2.6 * s, st, StrokeKind::Middle);
            arc(9.0, 8.0, 5.4, 0.0, 180.0);
            line(&[(9.0, 13.4), (9.0, 16.4)]);
            line(&[(6.2, 16.4), (11.8, 16.4)]);
            if icon == Icon::MicrophoneOff {
                line(&[(2.5, 2.5), (15.5, 15.0)]);
            }
        }
        Icon::Info => {
            p.circle_stroke(at(9.0, 9.0), 7.0 * s, st);
            line(&[(9.0, 8.2), (9.0, 12.8)]);
            p.circle_filled(at(9.0, 5.5), 1.0 * s, color);
        }
        Icon::More => {
            for x in [4.0, 9.0, 14.0] {
                p.circle_filled(at(x, 9.0), 1.4 * s, color);
            }
        }
        Icon::Chevron => line(&[(4.0, 6.8), (9.0, 11.8), (14.0, 6.8)]),
        Icon::ChevronUp => line(&[(4.0, 11.5), (9.0, 6.5), (14.0, 11.5)]),
        Icon::ChevronRight => line(&[(6.8, 4.0), (11.8, 9.0), (6.8, 14.0)]),
        Icon::Bell => {
            line(&[(3.0, 13.2), (4.6, 11.0), (4.6, 7.6)]);
            arc(9.0, 7.0, 4.4, -180.0, 0.0);
            line(&[(13.4, 7.6), (13.4, 11.0), (15.0, 13.2), (3.0, 13.2)]);
            arc(9.0, 14.2, 2.0, 15.0, 165.0);
        }
        Icon::Clips => {
            frame(2.0, 7.4, 16.0, 15.8);
            line(&[(2.0, 7.2), (2.0, 4.6), (15.6, 2.0), (16.0, 4.4), (2.6, 7.2)]);
            line(&[(5.6, 4.0), (7.6, 6.2)]);
            line(&[(10.4, 3.1), (12.4, 5.2)]);
        }
        Icon::Mixer => {
            for (x, y) in [(4.0, 11.0), (9.0, 5.5), (14.0, 9.0)] {
                line(&[(x, 2.0), (x, 16.0)]);
                p.rect_filled(Rect::from_center_size(at(x, y), vec2(4.6, 2.8) * s), 0.8 * s, color);
            }
        }
        Icon::Fps => {
            frame(1.5, 4.0, 16.5, 14.0);
            line(&[(7.0, 6.8), (4.4, 6.8), (4.4, 11.2)]);
            line(&[(4.4, 9.0), (6.4, 9.0)]);
            line(&[(8.4, 11.2), (8.4, 6.8), (10.4, 6.8), (10.4, 9.0), (8.4, 9.0)]);
            line(&[(13.9, 6.8), (12.0, 6.8), (12.0, 9.0), (13.9, 9.0), (13.9, 11.2), (12.0, 11.2)]);
        }
        Icon::Codec => {
            frame(1.5, 3.5, 16.5, 14.5);
            line(&[(4.8, 3.5), (4.8, 14.5)]);
            line(&[(13.2, 3.5), (13.2, 14.5)]);
            for y in [7.2, 10.8] {
                line(&[(1.5, y), (4.8, y)]);
                line(&[(13.2, y), (16.5, y)]);
            }
        }
        Icon::Chip => {
            frame(4.5, 4.5, 13.5, 13.5);
            frame(7.4, 7.4, 10.6, 10.6);
            for t in [6.8, 11.2] {
                line(&[(t, 1.8), (t, 4.5)]);
                line(&[(t, 13.5), (t, 16.2)]);
                line(&[(1.8, t), (4.5, t)]);
                line(&[(13.5, t), (16.2, t)]);
            }
        }
        Icon::Signal => {
            for (i, x) in [2.5, 6.8, 11.1, 15.4].into_iter().enumerate() {
                line(&[(x, 15.0), (x, 11.8 - i as f32 * 3.0)]);
            }
        }
        Icon::Disk => {
            frame(1.5, 9.5, 16.5, 15.0);
            line(&[(1.8, 9.5), (4.2, 3.2), (13.8, 3.2), (16.2, 9.5)]);
            p.circle_filled(at(13.4, 12.3), 1.0 * s, color);
        }
        Icon::Folder => {
            line(&[(1.8, 14.8), (1.8, 3.4), (7.0, 3.4), (8.8, 5.6), (16.2, 5.6), (16.2, 14.8), (1.8, 14.8)])
        }
        Icon::Plus => {
            line(&[(9.0, 3.5), (9.0, 14.5)]);
            line(&[(3.5, 9.0), (14.5, 9.0)]);
        }
        Icon::Star => {
            let r = |i: usize| if i.is_multiple_of(2) { 7.6 } else { 3.2 };
            let pt = |i: usize| {
                let a = (i as f32 * 36.0 - 90.0).to_radians();
                (9.0 + r(i) * a.cos(), 9.4 + r(i) * a.sin())
            };
            // Um polígono côncavo por triângulos.
            for i in (0..10).step_by(2) {
                fill(&[(9.0, 9.4), pt((i + 9) % 10), pt(i), pt(i + 1)]);
            }
        }
        Icon::List => {
            for y in [4.0, 9.0, 14.0] {
                line(&[(6.0, y), (16.0, y)]);
                p.circle_filled(at(2.8, y), 1.1 * s, color);
            }
        }
        Icon::Eye | Icon::EyeOff => {
            arc(9.0, 14.4, 8.8, -148.0, -32.0);
            arc(9.0, 3.6, 8.8, 32.0, 148.0);
            p.circle_stroke(at(9.0, 9.0), 2.2 * s, st);
            if icon == Icon::EyeOff {
                line(&[(3.0, 15.5), (15.0, 2.5)]);
            }
        }
        Icon::Expand => {
            line(&[(10.5, 2.5), (15.5, 2.5), (15.5, 7.5)]);
            line(&[(15.5, 2.5), (10.5, 7.5)]);
            line(&[(7.5, 15.5), (2.5, 15.5), (2.5, 10.5)]);
            line(&[(2.5, 15.5), (7.5, 10.5)]);
        }
        Icon::Restore => {
            line(&[(10.5, 2.5), (10.5, 7.5), (15.5, 7.5)]);
            line(&[(10.5, 7.5), (15.5, 2.5)]);
            line(&[(7.5, 15.5), (7.5, 10.5), (2.5, 10.5)]);
            line(&[(7.5, 10.5), (2.5, 15.5)]);
        }
        Icon::Warning => {
            line(&[(9.0, 2.2), (16.6, 15.4), (1.4, 15.4), (9.0, 2.2)]);
            line(&[(9.0, 6.8), (9.0, 11.0)]);
            p.circle_filled(at(9.0, 13.1), 0.9 * s, color);
        }
        Icon::Check => line(&[(3.0, 9.6), (7.2, 13.6), (15.0, 4.6)]),
    }
}
