use bevy::audio::AudioSource;

fn clip() -> AudioSource {
    AudioSource {
        bytes: include_bytes!("../../../assets/audio/home-ambience.ogg")
            .as_slice()
            .into(),
    }
}

#[cfg(test)]
mod tests {
    use bevy::audio::{Decodable, Source};

    use super::*;

    #[test]
    fn ambience_decodes_to_the_exact_stereo_master_length() {
        let decoder = clip().decoder();
        assert_eq!(decoder.sample_rate().get(), 48_000);
        assert_eq!(decoder.channels().get(), 2);
        assert_eq!(decoder.count(), 18_432_000 * 2);
    }
}
