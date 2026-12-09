use crate::theme::{self, ACCENT, LINE_HI, MUTED, SURFACE};
use eframe::egui;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Timer {
    acc: Duration,
    since: Option<Instant>,
}

fn fmt(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

impl Timer {
    pub fn toggle(&mut self) {
        match self.since.take() {
            Some(t) => self.acc += t.elapsed(),
            None => self.since = Some(Instant::now()),
        }
    }

    pub fn shown(&self) -> bool {
        self.since.is_some() || !self.acc.is_zero()
    }

    fn elapsed(&self) -> Duration {
        self.acc + self.since.map_or(Duration::ZERO, |t| t.elapsed())
    }

    /// Draws the pill at the top centre of the game; its rect is where the overlay takes the mouse.
    pub fn draw(&mut self, ctx: &egui::Context) -> Option<egui::Rect> {
        if !self.shown() {
            return None;
        }
        let t = self.elapsed();
        let color = if self.since.is_some() { ACCENT } else { MUTED };
        let pos = egui::pos2(
            ctx.content_rect().center().x,
            ctx.content_rect().top() + 8.0,
        );
        let r = egui::Area::new(egui::Id::unique("timer"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .pivot(egui::Align2::CENTER_TOP)
            .show(ctx, |ui| {
                let f = egui::Frame::new()
                    .fill(SURFACE)
                    .stroke(egui::Stroke::new(1.0, LINE_HI))
                    .corner_radius(12)
                    .inner_margin(egui::Margin::symmetric(14, 4))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(fmt(t))
                                .font(theme::cinzel_b(16.0))
                                .color(color),
                        );
                    });
                (
                    f.response.rect,
                    ui.interact(
                        f.response.rect,
                        egui::Id::unique("timer_hit"),
                        egui::Sense::click(),
                    ),
                )
            });
        let (rect, resp) = r.inner;
        if resp.clicked() {
            self.toggle();
        } else if resp.secondary_clicked() {
            *self = Self::default();
        }
        if let Some(s) = self.since {
            ctx.request_repaint_after(Duration::from_millis(
                1000 - (self.acc + s.elapsed()).subsec_millis() as u64,
            ));
        }
        self.shown().then_some(rect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_time() {
        assert_eq!(fmt(Duration::from_secs(65)), "01:05");
        assert_eq!(fmt(Duration::from_secs(3725)), "1:02:05");
    }
}
