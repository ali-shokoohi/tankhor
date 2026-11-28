#[test]
fn canonicalizer_matches_rfc8785_section_3_2_4() {
    let input = r#"{"numbers":[333333333.33333329,1E30,4.50,2e-3,1e-27],"string":"€$\u000f\nA'B\"\\\\\"/","literals":[null,true,false]}"#;
    // Independent published UTF-8 octets, not produced by the signing fixture.
    let hex = concat!(
        "7b226c69746572616c73223a5b6e756c6c2c747275652c66616c73655d2c",
        "226e756d62657273223a5b3333333333333333332e333333333333332c31652b33302c342e352c302e3030322c31652d32375d2c",
        "22737472696e67223a22e282ac245c75303030665c6e4127425c225c5c5c5c5c222f227d"
    );
    let expected: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    assert_eq!(
        serde_json_canonicalizer::pipe(input).unwrap().as_bytes(),
        expected
    );
}
