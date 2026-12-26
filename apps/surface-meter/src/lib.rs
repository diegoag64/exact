//! A level meter: one green bar, as wide as the level that the app sends.
#![forbid(unsafe_code)]

use exact_gpu_surface::*;

pub struct Meter {
    level: f32,
    bar: Option<VertexBuffer>,
}

impl Surface for Meter {
    const PIPELINES: &'static [Pipeline] = &[Pipeline {
        wgsl: wgsl!("bar.wgsl"),
        vertex: "corner",
        fragment: "fill",
        instance: &[VertexFormat::Float32x4, VertexFormat::Unorm8x4],
        bindings: &[],
        topology: Topology::TriangleStrip,
        blend: Blend::Over,
    }];

    fn new(_cx: &mut Cx) -> Result<Self, Refusal> {
        Ok(Self {
            level: 0.0,
            bar: None,
        })
    }

    fn device(&mut self, gpu: &mut Gpu<'_>) -> Result<(), Refusal> {
        self.bar = Some(gpu.vertex_buffer(20)?);
        Ok(())
    }

    fn input(&mut self, input: Input<'_>, cx: &mut Cx) {
        match input {
            Input::Message(level) => {
                if let Some(level) = level.parse::<f32>().ok().filter(|l| l.is_finite()) {
                    self.level = level.clamp(0.0, 1.0);
                }
            }
            Input::Pointer(p) if p.phase == Phase::Down => {
                let _ = cx.publish(format!("{{\"tapped\":{}}}", self.level));
            }
            _ => {}
        }
    }

    fn draw(&mut self, _view: &View, gpu: &mut Gpu<'_>) -> Result<Next, Refusal> {
        let bar = self.bar.ok_or("device runs before draw")?;
        // The corners in clip space, then the colour.
        let mut one = Vec::with_capacity(20);
        for edge in [-1.0, -1.0, self.level * 2.0 - 1.0, 1.0] {
            one.extend(edge.to_le_bytes());
        }
        one.extend([40, 180, 90, 255]);
        gpu.write(bar, 0, &one)?;
        gpu.pass([0.8, 0.8, 0.8, 1.0], |pass| {
            pass.pipeline(0);
            pass.vertices(bar);
            pass.draw(4, 1);
        })?;
        Ok(Next::Rest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_message_moves_the_bar_once() {
        let mut stage = Stage::<Meter>::new().unwrap();
        stage.run(Duration::from_secs(1)).unwrap();
        stage.input(Input::Message("0.75"));
        stage.run(Duration::from_secs(60)).unwrap();
        let frames = stage.frames();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[1].bytes[8..12], 0.5f32.to_le_bytes());
    }

    #[test]
    fn a_tap_publishes_the_level() {
        let mut stage = Stage::<Meter>::new().unwrap();
        stage.input(Input::Message("0.25"));
        stage.input(Input::Message("NaN"));
        let (phase, at) = (Phase::Down, [1.0; 2]);
        stage.input(Input::Pointer(Pointer { phase, at }));
        assert_eq!(stage.record().unwrap(), "{\"tapped\":0.25}");
    }
}
