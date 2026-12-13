//! The visitor: walks on the floor, slides along walls, looks around, and
//! can glide up to a picture to look at it closely.

use engine::glam::{Vec2, Vec3};

pub const EYE: f32 = 1.65;
pub const RADIUS: f32 = 0.35;

pub struct Walker {
    /// Feet on the floor.
    pub feet: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    /// Smoothed velocity, m/s (walking eases in and out).
    vel: Vec3,
    /// While looking at a picture: where the eye glides to, and the pose to
    /// return to.
    focus: Option<Focus>,
    /// Mouse and key turning still to come (degrees yaw, pitch): the view
    /// eases into it instead of jumping by each frame's mouse movement.
    turning: Vec2,
}

/// How quickly the view catches up with the mouse (seconds to cover about
/// two thirds of the way). Long enough to even out uneven mouse reports and
/// frame times, short enough not to feel like lag (Arnd: "Mouse turning is
/// somehow very abrupt.").
pub const TURN_EASE: f32 = 0.07;

#[derive(Clone, Copy)]
struct Focus {
    eye: Vec3,
    yaw: f32,
    pitch: f32,
    /// 0 at the start of the glide, 1 when there.
    t: f32,
    from_eye: Vec3,
    from_yaw: f32,
    from_pitch: f32,
}

impl Walker {
    pub fn new(feet: Vec3, yaw: f32) -> Walker {
        Walker { feet, yaw, pitch: 0.0, vel: Vec3::ZERO, focus: None, turning: Vec2::ZERO }
    }

    pub fn eye(&self) -> Vec3 {
        match self.focus {
            Some(f) => f.from_eye.lerp(f.eye, ease(f.t)),
            None => self.feet + Vec3::Y * EYE,
        }
    }

    pub fn view(&self) -> (f32, f32) {
        match self.focus {
            Some(f) => {
                let k = ease(f.t);
                (lerp_angle(f.from_yaw, f.yaw, k), f.from_pitch + (f.pitch - f.from_pitch) * k)
            }
            None => (self.yaw, self.pitch),
        }
    }

    pub fn focused(&self) -> bool {
        self.focus.is_some()
    }

    /// Standing before a picture, the glide to it finished.
    pub fn resting(&self) -> bool {
        self.focus.is_some_and(|f| f.t >= 1.0)
    }

    /// Glide to stand before a picture (centre, facing normal, height) so it
    /// fills most of the view.
    pub fn look_at(&mut self, center: Vec3, normal: Vec3, h: f32, w: f32, fov_y_deg: f32, aspect: f32) {
        let half = (fov_y_deg.to_radians() * 0.5).tan();
        let need_h = h * 0.5 / (half * 0.86);
        let need_w = w * 0.5 / (half * aspect * 0.86);
        let dist = need_h.max(need_w).max(0.45);
        let eye = center + normal * dist;
        let yaw = (-normal.x).atan2(-normal.z).to_degrees();
        let (from_yaw, from_pitch) = self.view();
        self.focus = Some(Focus { eye, yaw, pitch: 0.0, t: 0.0, from_eye: self.eye(), from_yaw, from_pitch });
    }

    pub fn leave_focus(&mut self) {
        if let Some(f) = self.focus.take() {
            // Back where the glide started, facing the picture.
            self.yaw = f.yaw;
            self.pitch = 0.0;
            self.feet = Vec3::new(f.from_eye.x, self.feet.y, f.from_eye.z);
        }
    }

    /// Move by input: `wish` is the wanted walking direction on the floor
    /// (length 0..1), `speed` m/s. Walls are (x, z) segments.
    pub fn walk(&mut self, wish: Vec3, speed: f32, dt: f32, walls: &[(Vec2, Vec2)]) {
        if let Some(f) = &mut self.focus {
            f.t = (f.t + dt / 1.1).min(1.0);
            return;
        }
        let target = Vec3::new(wish.x, 0.0, wish.z) * speed;
        // Ease towards the wanted velocity (about a third of a second).
        let k = 1.0 - (-dt * 7.0).exp();
        self.vel += (target - self.vel) * k;
        let mut p = self.feet + self.vel * dt;
        for _ in 0..3 {
            for &(a, b) in walls {
                let q = Vec2::new(p.x, p.z);
                let ab = b - a;
                let t = ((q - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
                let near = a + ab * t;
                let off = q - near;
                let d = off.length();
                if d < RADIUS && d > 1e-6 {
                    let push = off / d * (RADIUS - d);
                    p.x += push.x;
                    p.z += push.y;
                }
            }
        }
        self.feet = p;
    }

    /// After a portal moved the eye: carry on walking the same way.
    pub fn teleported(&mut self, eye: Vec3, yaw: f32) {
        let turn = (yaw - self.yaw).to_radians();
        let (s, c) = turn.sin_cos();
        self.vel = Vec3::new(self.vel.x * c + self.vel.z * s, 0.0, -self.vel.x * s + self.vel.z * c);
        self.yaw = yaw;
        self.feet = eye - Vec3::Y * EYE;
    }

    /// Turn by mouse or keys (degrees). Yaw grows towards +X from +Z, which
    /// is a turn to the LEFT (`Camera::right_xz(0)` is -X): a turn to the
    /// right is a negative `dyaw`.
    pub fn turn(&mut self, dyaw: f32, dpitch: f32) {
        if self.focus.is_some() {
            return;
        }
        self.yaw = (self.yaw + dyaw).rem_euclid(360.0);
        self.pitch = (self.pitch + dpitch).clamp(-70.0, 70.0);
    }

    /// Turn by the visitor's mouse or keys: added to the turn still to come,
    /// which [`Self::ease_turn`] plays out over the next frames.
    pub fn turn_eased(&mut self, dyaw: f32, dpitch: f32) {
        if self.focus.is_some() {
            self.turning = Vec2::ZERO;
            return;
        }
        self.turning += Vec2::new(dyaw, dpitch);
        // Never more pitch to come than there is room to look up or down.
        self.turning.y = self.turning.y.clamp(-70.0 - self.pitch, 70.0 - self.pitch);
    }

    /// Play out part of the turn still to come (frame-rate independent).
    pub fn ease_turn(&mut self, dt: f32) {
        if self.focus.is_some() {
            self.turning = Vec2::ZERO;
            return;
        }
        let k = 1.0 - (-dt.max(0.0) / TURN_EASE).exp();
        let mut step = self.turning * k;
        if self.turning.length() < 0.01 {
            step = self.turning;
        }
        self.turning -= step;
        self.turn(step.x, step.y);
    }
}

fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    let d = (b - a + 540.0).rem_euclid(360.0) - 180.0;
    a + d * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_negative_turn_faces_screen_right() {
        let mut w = Walker::new(Vec3::ZERO, 30.0);
        let right = engine::camera::Camera::right_xz(w.yaw);
        w.turn(-20.0, 0.0);
        assert!(engine::camera::Camera::facing_xz(w.yaw).dot(right) > 0.3);
    }

    #[test]
    fn mouse_turns_ease_in_and_arrive_whatever_the_frame_rate() {
        for dt in [1.0 / 30.0, 1.0 / 144.0] {
            let mut w = Walker::new(Vec3::ZERO, 0.0);
            w.turn_eased(30.0, 100.0);
            w.ease_turn(dt);
            assert!(w.yaw > 0.0 && w.yaw < 30.0 * 0.6, "a mouse jump is spread out: {}", w.yaw);
            let mut t = dt;
            while t < 0.25 {
                w.ease_turn(dt);
                t += dt;
            }
            assert!((w.yaw - 30.0).abs() < 1.0, "arrives within a quarter second: {}", w.yaw);
            assert!(w.pitch <= 70.0 && (w.pitch - 70.0).abs() < 2.0, "pitch stops at the limit: {}", w.pitch);
        }
    }

    #[test]
    fn walls_stop_the_walker() {
        let wall = [(Vec2::new(-5.0, 1.0), Vec2::new(5.0, 1.0))];
        let mut w = Walker::new(Vec3::ZERO, 0.0);
        for _ in 0..300 {
            w.walk(Vec3::Z, 2.0, 1.0 / 60.0, &wall);
        }
        assert!(w.feet.z <= 1.0 - RADIUS + 1e-3, "walked through the wall to {}", w.feet.z);
        assert!(w.feet.z > 0.5);
    }
}
