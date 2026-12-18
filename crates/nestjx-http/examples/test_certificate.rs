// Generate a fresh test identity for the Nest e2e clients without an OpenSSL CLI.
fn main() -> Result<(), rcgen::Error> {
    let identity =
        rcgen::generate_simple_self_signed(vec!["127.0.0.1".into(), "localhost".into()])?;
    print!(
        "{}{}",
        identity.cert.pem(),
        identity.signing_key.serialize_pem()
    );
    Ok(())
}
