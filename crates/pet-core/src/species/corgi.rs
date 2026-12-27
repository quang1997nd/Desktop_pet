use crate::behaviors::AudioCommand;
use crate::species::SpeciesBrain;

pub struct CorgiBrain;

impl SpeciesBrain for CorgiBrain {
    fn id(&self) -> &str {
        "corgi"
    }

    fn on_user_return(&self) -> Option<(String, Option<AudioCommand>)> {
        Some(("Mừng sen về! Gâu!".to_string(), Some(AudioCommand::Bark)))
    }
}
