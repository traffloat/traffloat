use std::f32::consts::{E, LN_2, PI};

use traffloat_util::noise::{Vec2, Vec3};

fn test_e2e(code: &str, tests: &[(Vec3, Vec2)]) {
    let ctx = crate::parse(code.into(), "test").unwrap();
    let pipeline = crate::compile(ctx).unwrap();
    if option_env!("DEBUG_PIPELINE").is_some() {
        eprintln!("Compiled pipeline: {pipeline:#?}");
    }

    let mut data = pipeline.new_data();
    let inputs: Vec<_> = tests.iter().map(|pair| pair.0).collect();
    data.set_num_coords(tests.len());
    pipeline.evaluate(&inputs, &mut data);

    let output_bufs = pipeline.output_registers.map(|register| data.borrow(register));
    for (i, &(_, expect)) in tests.iter().enumerate() {
        let actual = Vec2::new(output_bufs[0][i], output_bufs[1][i]);
        assert!(actual.is_finite());
        assert!(actual.distance_squared(expect) < 0.0001, "expect {actual:?} = {expect:?}");
    }
}

#[test]
fn simple_fcall() {
    test_e2e(
        r"
            out_x = in_x.Add(in_y)
            out_y = Mul(in_x, in_t)
        ",
        &[(Vec3::new(1.5, 3.0, 5.0), Vec2::new(4.5, 7.5))],
    );
}

#[test]
fn literal_output() {
    test_e2e(
        r"
            out_x = 1.0
            out_y = 1.0
        ",
        &[(Vec3::ZERO, Vec2::new(1.0, 1.0))],
    );
}

#[test]
fn reused_output() {
    test_e2e(
        r"
            a = in_x.Add(in_y)
            out_x = a
            out_y = Mul(a, 0.5).Add(in_t)
        ",
        &[(Vec3::new(1.5, 3.0, 5.0), Vec2::new(4.5, 7.25))],
    );
}

#[test]
fn identity() {
    test_e2e(
        r"
        out_x = in_x
        out_y = in_y
    ",
        &[(Vec3::new(PI, E, LN_2), Vec2::new(PI, E))],
    );
}

#[test]
fn multi_output_direct() {
    test_e2e(
        r"
        out_x, out_y = SinCos(in_x)
    ",
        &[(Vec3::new(PI, 0.1, 0.1), Vec2::new(0.0, -1.0))],
    );
}
