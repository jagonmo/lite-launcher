//! Lector mínimo del formato VDF/ACF de Valve:
//! `"clave" "valor"` o `"clave" { ... }`.

#[derive(Debug, PartialEq)]
enum Tok {
    Str(String),
    Open,
    Close,
}

fn tokens(s: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '{' => out.push(Tok::Open),
            '}' => out.push(Tok::Close),
            '"' => {
                let mut v = String::new();
                while let Some(c) = it.next() {
                    match c {
                        '"' => break,
                        // "C:\\Games" -> C:\Games
                        '\\' => {
                            if let Some(n) = it.next() {
                                v.push(n);
                            }
                        }
                        _ => v.push(c),
                    }
                }
                out.push(Tok::Str(v));
            }
            _ => {}
        }
    }
    out
}

/// Todos los valores cuya clave sea `key` (sin distinguir mayúsculas), a cualquier profundidad.
pub fn values(text: &str, key: &str) -> Vec<String> {
    let t = tokens(text);
    t.windows(2)
        .filter_map(|w| match (&w[0], &w[1]) {
            (Tok::Str(k), Tok::Str(v)) if k.eq_ignore_ascii_case(key) => Some(v.clone()),
            _ => None,
        })
        .collect()
}

pub fn first(text: &str, key: &str) -> Option<String> {
    values(text, key).into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIBS: &str = r#"
"libraryfolders"
{
    "0" { "path"  "C:\\Program Files (x86)\\Steam"  "apps" { "620" "1" } }
    "1" { "path"  "D:\\SteamLibrary" }
}"#;

    #[test]
    fn lee_rutas_con_escapes() {
        assert_eq!(
            values(LIBS, "path"),
            vec!["C:\\Program Files (x86)\\Steam", "D:\\SteamLibrary"]
        );
    }

    #[test]
    fn primer_valor_y_mayusculas() {
        let acf = r#""AppState" { "appid" "620" "Name" "Portal 2" "StateFlags" "4" }"#;
        assert_eq!(first(acf, "appid").as_deref(), Some("620"));
        assert_eq!(first(acf, "name").as_deref(), Some("Portal 2"));
        assert_eq!(first(acf, "missing"), None);
    }

    #[test]
    fn llave_seguida_de_bloque_no_es_valor() {
        assert!(values(LIBS, "apps").is_empty());
    }
}
