//! Verificação das assinaturas minisign com as chaves públicas embutidas.

use crate::error::{Error, Result};
use minisign_verify::{PublicKey, Signature};

#[cfg_attr(test, allow(dead_code))]
const KEYS: &str = include_str!("../keys/release.pub");

/// Chaves de um arquivo: uma por linha; comentários são ignorados.
pub fn parse_keys(text: &str) -> Vec<PublicKey> {
    text.lines()
        .map(str::trim)
        .filter(|l| l.starts_with("RW"))
        .filter_map(|l| PublicKey::from_base64(l).ok())
        .collect()
}

/// Chaves aceitas por este executável. Ter mais de uma permite trocar a chave
/// sem abandonar quem ainda está em uma versão antiga.
pub fn trusted_keys() -> Vec<PublicKey> {
    #[cfg(test)]
    return crate::tests::trusted();
    #[cfg(all(feature = "test-server", not(test)))]
    if let Ok(k) = std::env::var("RUSTCLIPPER_TEST_UPDATE_KEY") {
        return parse_keys(&k);
    }
    #[cfg(not(test))]
    parse_keys(KEYS)
}

/// Confere os bytes exatos recebidos.
pub fn verify(data: &[u8], signature: &str, keys: &[PublicKey]) -> Result<()> {
    if keys.is_empty() {
        return Err(Error::NoKey);
    }
    let s = Signature::decode(signature).map_err(|e| Error::Signature(e.to_string()))?;
    // Só o formato com resumo prévio: o antigo não é mais gerado.
    if keys.iter().any(|k| k.verify(data, &s, false).is_ok()) {
        return Ok(());
    }
    Err(Error::Signature("nenhuma chave aceita confere".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (minisign::KeyPair, Vec<PublicKey>) {
        let k = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap();
        let p = parse_keys(&k.pk.to_base64());
        (k, p)
    }
    fn sign(k: &minisign::KeyPair, data: &[u8]) -> String {
        minisign::sign(None, &k.sk, data, None, None).unwrap().into_string()
    }

    #[test]
    fn only_the_exact_bytes_and_key_verify() {
        let ((k, p), (other, q)) = (pair(), pair());
        let s = sign(&k, b"manifesto");
        assert!(verify(b"manifesto", &s, &p).is_ok());
        assert!(matches!(verify(b"manifesto ", &s, &p), Err(Error::Signature(_))));
        assert!(matches!(verify(b"manifesto", &s, &q), Err(Error::Signature(_))));
        assert!(matches!(verify(b"manifesto", "lixo", &p), Err(Error::Signature(_))));
        assert!(matches!(verify(b"manifesto", &s, &[]), Err(Error::NoKey)));
        // Troca de chave: vale a assinatura de qualquer uma das duas.
        let both = [p, q].concat();
        assert!(verify(b"x", &sign(&other, b"x"), &both).is_ok());
    }

    #[test]
    fn bundled_key_file_is_well_formed() {
        let lines =
            KEYS.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with(['#', 'u'])).count();
        assert_eq!(parse_keys(KEYS).len(), lines);
    }
}
