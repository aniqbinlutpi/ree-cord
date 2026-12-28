//! Critically damped spring: moves to a target quickly without bouncing.

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f64,
    velocity: f64,
}

impl Spring {
    pub fn at_rest(value: f64) -> Self {
        Self { value, velocity: 0.0 }
    }

    /// Advances by `dt` seconds using the exact solution, so it is stable at
    /// any step size.
    pub fn step(&mut self, target: f64, speed: f64, dt: f64) {
        let offset = self.value - target;
        let push = self.velocity + speed * offset;
        let decay = (-speed * dt).exp();
        self.value = target + (offset + push * dt) * decay;
        self.velocity = (self.velocity - speed * push * dt) * decay;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaches_the_target_without_overshooting() {
        let mut spring = Spring::at_rest(1.0);
        let mut last = 1.0;
        for _ in 0..480 {
            spring.step(2.0, 8.0, 1.0 / 240.0);
            assert!(spring.value >= last && spring.value <= 2.0);
            last = spring.value;
        }
        assert!((spring.value - 2.0).abs() < 1e-4);
    }

    #[test]
    fn step_size_does_not_change_the_result() {
        let (mut fine, mut coarse) = (Spring::at_rest(0.0), Spring::at_rest(0.0));
        for _ in 0..100 {
            fine.step(5.0, 8.0, 0.001);
        }
        coarse.step(5.0, 8.0, 0.1);
        assert!((fine.value - coarse.value).abs() < 1e-9);
    }
}
