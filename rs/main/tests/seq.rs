use glicol::Engine;

/// Peak level of the left channel over the samples a..b.
fn peak(out: &[f32], a: usize, b: usize) -> f32 { out[a..b].iter().fold(0f32, |m, x| m.max(x.abs())) }

fn render(code: &str, samples: usize) -> Vec<f32> {
    let mut engine = Engine::<128>::new();
    engine.update_with_code(code).unwrap();
    let mut out = Vec::new();
    while out.len() < samples { out.extend_from_slice(&engine.next_block(vec![])[0]); }
    out
}

#[test]
fn seq_steps_are_spread_over_the_bar() {
    // 120 bpm at 44100 Hz: a bar is 88200 samples, so each of 4 steps is 22050
    let out = render("o: seq _ _ 60 _ >> sawsynth 0.001 0.05", 88200);
    assert!(peak(&out, 22050, 43000) < 0.001, "nothing before the third step");
    assert!(peak(&out, 44100, 46100) > 0.05, "the third step sounds at 44100");
}
