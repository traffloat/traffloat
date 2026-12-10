use crate::context::{Index, Output, Param, Value};

#[test]
fn chain_dot_call() {
    let (values, output) = super::parse(
        r"
            out_x = in_x.Mul(-20).Add(4e3)
        "
        .into(),
        "",
    )
    .unwrap()
    .into_values();
    let sum = output[Output::X].unwrap();

    let Value::FnCall(add_call) = values.get(sum.0).unwrap().as_ref().unwrap() else { panic!() };
    assert_eq!(add_call.name, "Add");
    let [prod, four] = add_call.pos_args[..].try_into().unwrap();

    let Value::LitNum(four) = values.get(four.0).unwrap().as_ref().unwrap() else { panic!() };
    assert_eq!(four, "4e3");

    let Value::FnCall(mul_call) = values.get(prod.0).unwrap().as_ref().unwrap() else { panic!() };
    assert_eq!(mul_call.name, "Mul");
    let [inx, twenty] = mul_call.pos_args[..].try_into().unwrap();

    let Value::LitNum(twenty) = values.get(twenty.0).unwrap().as_ref().unwrap() else { panic!() };
    assert_eq!(twenty, "-20");

    let Value::Param(Param::X) = values.get(inx.0).unwrap().as_ref().unwrap() else { panic!() };
}

#[test]
fn multi_assign() {
    let (values, output) = super::parse(
        r"
            a, b = in_x.SinCos()
            out_x = a.Add(b);
        "
        .into(),
        "",
    )
    .unwrap()
    .into_values();
    let sum = output[Output::X].unwrap();

    let Value::FnCall(add_call) = values.get(sum.0).unwrap().as_ref().unwrap() else { panic!() };
    assert_eq!(add_call.name, "Add");
    assert!(add_call.options.is_empty());
    let [a, b] = add_call.pos_args[..].try_into().unwrap();

    let Value::Index(Index { value: a_base, index: 0 }) =
        values.get(a.0).unwrap().as_ref().unwrap()
    else {
        panic!()
    };
    let Value::Index(Index { value: b_base, index: 1 }) =
        values.get(b.0).unwrap().as_ref().unwrap()
    else {
        panic!()
    };
    assert_eq!(a_base, b_base);

    let Value::FnCall(trigo_call) = values.get(a_base.0).unwrap().as_ref().unwrap() else {
        panic!()
    };
    assert_eq!(trigo_call.name, "SinCos");
    assert!(trigo_call.options.is_empty());
}
