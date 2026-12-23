use glicol_synth::{envelope::Adsr, signal::ConstSig, AudioContextBuilder, Message};

const SR: usize = 44100;

#[test]
fn attack_starts_at_the_current_level() {
    let mut context = AudioContextBuilder::<128>::new().sr(SR).channels(1).build();
    let gate = context.add_mono_node(ConstSig::new(1.0));
    let adsr = context.add_stereo_node(
        Adsr::new()
            .attack(0.05)
            .decay(0.05)
            .sustain(0.8)
            .release(0.2),
    );
    context.chain(vec![gate, adsr, context.destination]);

    // Press the note, release it, and press it again before it has faded out.
    let mut out = vec![];
    for value in [1.0, 0.0, 1.0] {
        context.send_msg(gate, Message::SetToNumber(0, value));
        for _ in 0..40 {
            out.extend_from_slice(&context.next_block()[0]);
        }
    }

    // The fastest change is the attack: from 0 to 1 in 2205 samples.
    let jump = out
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max);
    assert!(jump < 1e-3, "the envelope jumps by {jump}");
}
