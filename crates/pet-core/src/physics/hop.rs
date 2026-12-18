use rand::Rng;

use crate::physics::PetBody;
use crate::species::SpeciesManifest;

pub fn start_hop<R: Rng>(body: &mut PetBody, manifest: &SpeciesManifest, rng: &mut R) {
    if rng.gen::<f32>() < 0.35 {
        body.face(-body.direction);
    }
    let vx = body.direction as f32 * manifest.physics.hop_speed_x;
    let vy = -manifest.physics.hop_speed_y;
    body.fly(vx, vy, None, 0.0);
}
