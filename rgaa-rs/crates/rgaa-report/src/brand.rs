//! Validated cabinet branding shared by HTML reports and declarations.

use std::{
    io::{Cursor, Read},
    path::{Path, PathBuf},
};

use base64::Engine as _;
use serde::{Deserialize, Deserializer, Serialize};

use crate::ReportError;

const MAX_LOGO_BYTES: usize = 1_048_576;

/// Cabinet identity applied to generated HTML (and therefore Chromium PDFs).
#[derive(Debug, Clone, Serialize)]
pub struct CabinetBrand {
    pub(crate) name: String,
    pub(crate) logo_data_uri: Option<String>,
    pub(crate) primary_color: String,
    pub(crate) secondary_color: String,
}

/// A logo supplied either as a data URI or as a local file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum BrandLogo {
    DataUri(String),
    Path(PathBuf),
}

impl CabinetBrand {
    /// Validates cabinet settings before they reach HTML or CSS.
    ///
    /// Logo paths are local file access: only pass paths from trusted settings.
    ///
    /// # Errors
    ///
    /// Returns [`ReportError::InvalidInput`] when a name, color, contrast, or logo is invalid,
    /// or [`ReportError::LogoIo`] when the logo file cannot be read.
    #[must_use = "utiliser la configuration validée ou traiter l’erreur"]
    pub fn new(
        name: impl Into<String>,
        logo: Option<BrandLogo>,
        primary_color: impl Into<String>,
        secondary_color: impl Into<String>,
    ) -> Result<Self, ReportError> {
        let name = name.into();
        let primary_color = primary_color.into();
        let secondary_color = secondary_color.into();
        if name.trim().is_empty() || name.len() > 200 {
            return Err(ReportError::invalid_input(
                "nom du cabinet vide ou trop long",
            ));
        }
        for color in [&primary_color, &secondary_color] {
            if !valid_color(color) {
                return Err(ReportError::invalid_input(
                    "couleur de marque invalide (format #RRGGBB requis)",
                ));
            }
            if contrast_ratio(color, "#FFFFFF") < 4.5 {
                return Err(ReportError::invalid_input(
                    "contraste de marque inférieur à 4,5:1 sur fond blanc",
                ));
            }
        }
        let logo_data_uri = logo.map(logo_data_uri).transpose()?;
        Ok(Self {
            name,
            logo_data_uri,
            primary_color,
            secondary_color,
        })
    }
}

impl<'de> Deserialize<'de> for CabinetBrand {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct SerializedBrand {
            name: String,
            logo_data_uri: Option<String>,
            primary_color: String,
            secondary_color: String,
        }

        let raw = SerializedBrand::deserialize(deserializer)?;
        Self::new(
            raw.name,
            raw.logo_data_uri.map(BrandLogo::DataUri),
            raw.primary_color,
            raw.secondary_color,
        )
        .map_err(serde::de::Error::custom)
    }
}

fn valid_color(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

fn contrast_ratio(foreground: &str, background: &str) -> f64 {
    fn luminance(color: &str) -> f64 {
        let r = u8::from_str_radix(&color[1..3], 16).unwrap_or(0);
        let g = u8::from_str_radix(&color[3..5], 16).unwrap_or(0);
        let b = u8::from_str_radix(&color[5..7], 16).unwrap_or(0);
        let linear = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }
    let (a, b) = (luminance(foreground), luminance(background));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn logo_data_uri(logo: BrandLogo) -> Result<String, ReportError> {
    let (mime, bytes) = match logo {
        BrandLogo::DataUri(uri) => {
            let (mime, encoded) = ["image/png", "image/jpeg", "image/webp"]
                .iter()
                .find_map(|mime| {
                    uri.strip_prefix(&format!("data:{mime};base64,"))
                        .map(|s| (*mime, s))
                })
                .ok_or_else(|| {
                    ReportError::invalid_input(
                        "logo : seuls PNG, JPEG et WebP en base64 sont acceptés",
                    )
                })?;
            if encoded.len() > MAX_LOGO_BYTES.div_ceil(3) * 4 {
                return Err(ReportError::invalid_input(
                    "logo trop volumineux (max. 1 Mio)",
                ));
            }
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .map_err(|_| ReportError::invalid_input("logo base64 invalide"))?;
            (mime, bytes)
        }
        BrandLogo::Path(path) => read_logo(&path)?,
    };
    if bytes.is_empty() || bytes.len() > MAX_LOGO_BYTES || !matches_logo(mime, &bytes) {
        return Err(ReportError::invalid_input(
            "logo vide, trop volumineux (max. 1 Mio) ou type de fichier incohérent",
        ));
    }
    let format = match mime {
        "image/png" => image::ImageFormat::Png,
        "image/jpeg" => image::ImageFormat::Jpeg,
        "image/webp" => image::ImageFormat::WebP,
        _ => {
            return Err(ReportError::invalid_input(
                "type de logo non pris en charge",
            ))
        }
    };
    let mut reader = image::ImageReader::with_format(Cursor::new(&bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    reader
        .decode()
        .map_err(|error| ReportError::invalid_input(format!("logo image invalide : {error}")))?;
    Ok(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

fn read_logo(path: &Path) -> Result<(&'static str, Vec<u8>), ReportError> {
    let metadata = std::fs::metadata(path).map_err(|source| ReportError::LogoIo {
        path: path.to_path_buf(),
        source,
    })?;
    if !metadata.is_file() || metadata.len() > MAX_LOGO_BYTES as u64 {
        return Err(ReportError::invalid_input(
            "logo trop volumineux ou chemin non fichier (max. 1 Mio)",
        ));
    }
    let file = std::fs::File::open(path).map_err(|source| ReportError::LogoIo {
        path: path.to_path_buf(),
        source,
    })?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_LOGO_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|source| ReportError::LogoIo {
            path: path.to_path_buf(),
            source,
        })?;
    if bytes.len() > MAX_LOGO_BYTES {
        return Err(ReportError::invalid_input(
            "logo trop volumineux (max. 1 Mio)",
        ));
    }
    let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        "image/jpeg"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else {
        return Err(ReportError::invalid_input(
            "type de logo non pris en charge",
        ));
    };
    Ok((mime, bytes))
}

fn matches_logo(mime: &str, bytes: &[u8]) -> bool {
    match mime {
        "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => bytes.starts_with(b"\xff\xd8\xff"),
        "image/webp" => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brand(name: &str, primary: &str, secondary: &str) -> Result<CabinetBrand, ReportError> {
        CabinetBrand::new(name, None, primary, secondary)
    }

    #[test]
    fn valide_couleurs_contraste_et_logo() {
        assert!(brand("<script>", "#123456", "#234567").is_ok());
        assert!(brand("Cabinet", "red;}body{", "#234567").is_err());
        assert!(brand("Cabinet", "#FFFFFF", "#234567").is_err());
        assert!(CabinetBrand::new(
            "Cabinet",
            Some(BrandLogo::DataUri(
                "data:image/svg+xml;base64,PHN2Zz4=".into()
            )),
            "#123456",
            "#234567"
        )
        .is_err());
        for (mime, bytes) in [
            ("image/png", b"\x89PNG\r\n\x1a\n".as_slice()),
            ("image/jpeg", b"\xff\xd8\xff".as_slice()),
            ("image/webp", b"RIFF\0\0\0\0WEBPVP8 ".as_slice()),
        ] {
            let uri = format!(
                "data:{mime};base64,{}",
                base64::engine::general_purpose::STANDARD.encode(bytes)
            );
            assert!(CabinetBrand::new(
                "Cabinet",
                Some(BrandLogo::DataUri(uri)),
                "#123456",
                "#234567"
            )
            .is_err());
        }
        let oversized = format!("data:image/png;base64,{}", "A".repeat(1_500_000));
        assert!(CabinetBrand::new(
            "Cabinet",
            Some(BrandLogo::DataUri(oversized)),
            "#123456",
            "#234567"
        )
        .is_err());
        assert!(CabinetBrand::new(
            "Cabinet",
            Some(BrandLogo::DataUri("data:image/png;base64,Zm9v".into())),
            "#123456",
            "#234567"
        )
        .is_err());
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(1, 1)
            .write_to(&mut png, image::ImageFormat::Png)
            .expect("PNG test valide");
        let uri = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png.into_inner())
        );
        assert!(CabinetBrand::new(
            "Cabinet",
            Some(BrandLogo::DataUri(uri)),
            "#123456",
            "#234567"
        )
        .is_ok());
    }

    #[test]
    fn serde_roundtrip_revalidates_brand_fields() {
        let brand = brand("Cabinet", "#123456", "#234567").expect("marque valide");
        let json = serde_json::to_string(&brand).expect("sérialisation");
        let restored: CabinetBrand = serde_json::from_str(&json).expect("désérialisation");
        assert_eq!(restored.name, "Cabinet");
        let unsafe_json = r##"{"name":"Cabinet","logo_data_uri":null,"primary_color":"red;}body{","secondary_color":"#234567"}"##;
        assert!(serde_json::from_str::<CabinetBrand>(unsafe_json).is_err());
    }

    #[test]
    fn logo_file_error_keeps_io_source() {
        let path = std::env::temp_dir().join(format!("missing-logo-{}", std::process::id()));
        let error = CabinetBrand::new("Cabinet", Some(BrandLogo::Path(path)), "#123456", "#234567")
            .expect_err("fichier absent");
        assert!(matches!(error, ReportError::LogoIo { .. }));
        assert!(std::error::Error::source(&error).is_some());
    }
}
