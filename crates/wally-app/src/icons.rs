//! Crisp lightweight vector symbols rendered with `iced::widget::canvas`.

use iced::{
    Color, Element, Length, Point, Rectangle, Renderer, Size, Theme, mouse,
    widget::{
        Canvas,
        canvas::{self, Frame, Geometry, LineCap, LineJoin, Path, Stroke},
    },
};

/// Minimal Fluent-style outline icons matching Windows 11 and Bing Wallpaper controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Symbol {
    Home,
    Library,
    Settings,
    Feedback,
    About,
    HeartOutline,
    HeartFilled,
    Refresh,
    Plus,
    Trash,
    ChevronDown,
}

#[derive(Debug, Clone, Copy)]
struct VectorIcon {
    symbol: Symbol,
    color: Color,
}

/// Builds a crisp vector symbol element at `size` logical pixels using `color`.
pub fn view<'a, Message: 'a>(symbol: Symbol, size: f32, color: Color) -> Element<'a, Message> {
    Canvas::new(VectorIcon { symbol, color })
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .into()
}

impl<Message> canvas::Program<Message> for VectorIcon {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let w = bounds.width;
        let h = bounds.height;
        let p = |nx: f32, ny: f32| Point::new(nx * w, ny * h);
        let stroke = Stroke::default()
            .with_width((w * 0.085).max(1.35))
            .with_color(self.color)
            .with_line_cap(LineCap::Round)
            .with_line_join(LineJoin::Round);

        match self.symbol {
            Symbol::Home => {
                let house = Path::new(|b| {
                    b.move_to(p(0.14, 0.46));
                    b.line_to(p(0.50, 0.16));
                    b.line_to(p(0.86, 0.46));
                    b.move_to(p(0.24, 0.40));
                    b.line_to(p(0.24, 0.84));
                    b.line_to(p(0.76, 0.84));
                    b.line_to(p(0.76, 0.40));
                    b.move_to(p(0.42, 0.84));
                    b.line_to(p(0.42, 0.56));
                    b.line_to(p(0.58, 0.56));
                    b.line_to(p(0.58, 0.84));
                });
                frame.stroke(&house, stroke);
            }
            Symbol::Library => {
                let books = Path::new(|b| {
                    // Left standing book
                    b.rectangle(p(0.16, 0.22), Size::new(w * 0.16, h * 0.58));
                    // Middle standing book
                    b.rectangle(p(0.40, 0.18), Size::new(w * 0.16, h * 0.62));
                    // Tilted right book
                    b.move_to(p(0.64, 0.22));
                    b.line_to(p(0.76, 0.19));
                    b.line_to(p(0.88, 0.77));
                    b.line_to(p(0.76, 0.80));
                    b.close();
                });
                frame.stroke(&books, stroke);
            }
            Symbol::Settings => {
                let center = p(0.50, 0.50);
                let inner = Path::circle(center, w * 0.14);
                let outer = Path::circle(center, w * 0.29);
                frame.stroke(&inner, stroke);
                frame.stroke(&outer, stroke);
                let teeth = Path::new(|b| {
                    for i in 0u8..8 {
                        let angle = f32::from(i) * std::f32::consts::FRAC_PI_4;
                        let (sin_a, cos_a) = angle.sin_cos();
                        b.move_to(Point::new(
                            center.x + cos_a * w * 0.29,
                            center.y + sin_a * h * 0.29,
                        ));
                        b.line_to(Point::new(
                            center.x + cos_a * w * 0.40,
                            center.y + sin_a * h * 0.40,
                        ));
                    }
                });
                frame.stroke(&teeth, stroke);
            }
            Symbol::Feedback => {
                let bubble = Path::new(|b| {
                    b.move_to(p(0.16, 0.22));
                    b.line_to(p(0.84, 0.22));
                    b.line_to(p(0.84, 0.68));
                    b.line_to(p(0.46, 0.68));
                    b.line_to(p(0.28, 0.84));
                    b.line_to(p(0.28, 0.68));
                    b.line_to(p(0.16, 0.68));
                    b.close();
                    b.move_to(p(0.32, 0.39));
                    b.line_to(p(0.68, 0.39));
                    b.move_to(p(0.32, 0.52));
                    b.line_to(p(0.56, 0.52));
                });
                frame.stroke(&bubble, stroke);
            }
            Symbol::About => {
                let ring = Path::circle(p(0.50, 0.50), w * 0.36);
                let stem = Path::new(|b| {
                    b.move_to(p(0.50, 0.46));
                    b.line_to(p(0.50, 0.70));
                });
                let dot = Path::circle(p(0.50, 0.31), (w * 0.045).max(1.0));
                frame.stroke(&ring, stroke);
                frame.stroke(&stem, stroke);
                frame.fill(&dot, self.color);
            }
            Symbol::HeartOutline | Symbol::HeartFilled => {
                let heart = Path::new(|b| {
                    b.move_to(p(0.50, 0.82));
                    b.line_to(p(0.18, 0.50));
                    b.quadratic_curve_to(p(0.12, 0.26), p(0.32, 0.22));
                    b.quadratic_curve_to(p(0.45, 0.20), p(0.50, 0.33));
                    b.quadratic_curve_to(p(0.55, 0.20), p(0.68, 0.22));
                    b.quadratic_curve_to(p(0.88, 0.26), p(0.82, 0.50));
                    b.close();
                });
                if self.symbol == Symbol::HeartFilled {
                    frame.fill(&heart, self.color);
                } else {
                    frame.stroke(&heart, stroke);
                }
            }
            Symbol::Refresh => {
                let arrow = Path::new(|b| {
                    b.move_to(p(0.76, 0.34));
                    b.quadratic_curve_to(p(0.50, 0.14), p(0.24, 0.36));
                    b.quadratic_curve_to(p(0.16, 0.64), p(0.42, 0.80));
                    b.quadratic_curve_to(p(0.68, 0.86), p(0.80, 0.60));
                    // Arrowhead
                    b.move_to(p(0.60, 0.36));
                    b.line_to(p(0.78, 0.36));
                    b.line_to(p(0.78, 0.18));
                });
                frame.stroke(&arrow, stroke);
            }
            Symbol::Plus => {
                let plus = Path::new(|b| {
                    b.move_to(p(0.50, 0.20));
                    b.line_to(p(0.50, 0.80));
                    b.move_to(p(0.20, 0.50));
                    b.line_to(p(0.80, 0.50));
                });
                frame.stroke(&plus, stroke);
            }
            Symbol::Trash => {
                let trash = Path::new(|b| {
                    b.move_to(p(0.20, 0.28));
                    b.line_to(p(0.80, 0.28));
                    b.move_to(p(0.38, 0.28));
                    b.line_to(p(0.40, 0.18));
                    b.line_to(p(0.60, 0.18));
                    b.line_to(p(0.62, 0.28));
                    b.move_to(p(0.28, 0.28));
                    b.line_to(p(0.32, 0.82));
                    b.line_to(p(0.68, 0.82));
                    b.line_to(p(0.72, 0.28));
                });
                frame.stroke(&trash, stroke);
            }
            Symbol::ChevronDown => {
                let chevron = Path::new(|b| {
                    b.move_to(p(0.20, 0.36));
                    b.line_to(p(0.50, 0.66));
                    b.line_to(p(0.80, 0.36));
                });
                frame.stroke(&chevron, stroke);
            }
        }

        vec![frame.into_geometry()]
    }
}
