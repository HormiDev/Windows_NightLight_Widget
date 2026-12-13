use win_nightlight_lib::{ColorTemperature, ErrorKind, Nightlight};

const MAX_KELVIN: i16 = 6500;
const KELVIN_PER_PERCENT: i16 = 53;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub strength: Option<u8>,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlError {
    Unavailable,
    Registry,
    PreviewCleanup,
}

impl ControlError {
    /// Devuelve el mensaje visible para este fallo de lectura o aplicación.
    pub fn message(self) -> &'static str {
        match self {
            Self::Unavailable => "El control directo no está disponible en este equipo.",
            Self::Registry => "No se pudo acceder al ajuste de luz nocturna.",
            Self::PreviewCleanup => {
                "Abre Configuración y mueve su deslizador para finalizar la vista previa."
            }
        }
    }
}

impl From<win_nightlight_lib::Error> for ControlError {
    /// Traduce el error de la biblioteca a un estado apto para la interfaz.
    fn from(error: win_nightlight_lib::Error) -> Self {
        match error.kind() {
            ErrorKind::NotFound | ErrorKind::Decode | ErrorKind::Encode => Self::Unavailable,
            ErrorKind::PreviewCleanup => Self::PreviewCleanup,
            _ => Self::Registry,
        }
    }
}

pub struct NightLight(Nightlight);

impl NightLight {
    /// Crea un controlador para los ajustes de luz nocturna del usuario actual.
    pub fn new() -> Self {
        Self(Nightlight::new())
    }

    /// Lee la intensidad y el estado. Devuelve un fallo si Windows no admite el filtro.
    pub fn read(&self) -> Result<Snapshot, ControlError> {
        let active = self.active()?;
        let strength = self
            .0
            .read_settings()?
            .color_temperature()
            .map(strength_from_kelvin);
        Ok(Snapshot { strength, active })
    }

    /// Devuelve el estado de encendido si Windows admite la luz nocturna.
    fn active(&self) -> Result<bool, ControlError> {
        let state = self.0.read_state()?;
        if !state.is_usable() {
            return Err(ControlError::Unavailable);
        }
        Ok(state.is_active())
    }

    /// Guarda un porcentaje de intensidad y devuelve la configuración leída tras el cambio.
    pub fn apply(&self, strength: u8) -> Result<Snapshot, ControlError> {
        self.active()?;
        let temperature = ColorTemperature::new(kelvin_from_strength(strength))?;
        self.0.apply_color_temperature(temperature)?;
        self.read()
    }

    /// Invierte el estado real hasta la siguiente transición del horario y devuelve la lectura.
    pub fn toggle(&self) -> Result<Snapshot, ControlError> {
        self.active()?;
        self.0.toggle()?;
        self.read()
    }
}

/// Convierte la intensidad de la app (0–100) a la temperatura usada por Windows (K).
fn kelvin_from_strength(strength: u8) -> u16 {
    (MAX_KELVIN - i16::from(strength.min(100)) * KELVIN_PER_PERCENT) as u16
}

/// Devuelve el porcentaje entero más cercano a una temperatura válida en kelvin.
fn strength_from_kelvin(kelvin: i16) -> u8 {
    let reduction = MAX_KELVIN - kelvin.clamp(1200, MAX_KELVIN);
    ((reduction + KELVIN_PER_PERCENT / 2) / KELVIN_PER_PERCENT) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// Comprueba los extremos y el valor medio de la escala de intensidad.
    fn maps_expected_temperatures() {
        assert_eq!(kelvin_from_strength(0), 6500);
        assert_eq!(kelvin_from_strength(50), 3850);
        assert_eq!(kelvin_from_strength(100), 1200);
        assert_eq!(strength_from_kelvin(4050), 46);
    }

    #[test]
    /// Verifica que guardar y leer no desplaza ningún porcentaje de la interfaz.
    fn preserves_every_slider_position() {
        for strength in 0..=100 {
            assert_eq!(
                strength_from_kelvin(kelvin_from_strength(strength) as i16),
                strength
            );
        }
    }

    #[test]
    #[ignore = "Lee la configuración real del usuario de Windows"]
    /// Confirma que la biblioteca puede leer el formato del equipo sin escribir en él.
    fn reads_current_windows_settings() {
        let snapshot = NightLight::new()
            .read()
            .expect("No se pudo leer Luz nocturna");
        assert!(snapshot.strength.is_none_or(|strength| strength <= 100));
    }
}
