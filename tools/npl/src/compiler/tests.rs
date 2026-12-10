use traffloat_util::noise::{Vec2, Vec3};

#[rstest::rstest]
fn e2e(
    #[files("src/compiler/fixtures/*.npl")]
    #[mode = str]
    code: &str,
) {
    let mut tests = Vec::new();
    for case_line in code.lines() {
        if let Some(case) = case_line.strip_prefix("// TEST CASE: ") {
            tests.push(parse_test_case_line(case));
        }
    }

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

fn parse_test_case_line(line: &str) -> (Vec3, Vec2) {
    let line = line.strip_prefix('(').unwrap();
    let (in_x, line) = line.trim_start().split_once(',').unwrap();
    let (in_y, line) = line.trim_start().split_once(',').unwrap();
    let (in_t, line) = line.trim_start().split_once(')').unwrap();
    let line = line.trim_start().strip_prefix("->").unwrap();
    let line = line.trim_start().strip_prefix("(").unwrap();
    let (out_x, line) = line.trim_start().split_once(',').unwrap();
    let (out_y, line) = line.trim_start().split_once(')').unwrap();
    assert!(line.is_empty());

    let input = Vec3::new(
        in_x.trim_end().parse().unwrap(),
        in_y.trim_end().parse().unwrap(),
        in_t.trim_end().parse().unwrap(),
    );
    let output = Vec2::new(
        out_x.trim_end().parse().unwrap(),
        out_y.trim_end().parse().unwrap(),
    );
    (input, output)
}
