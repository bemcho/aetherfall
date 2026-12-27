// Which directional light is the sun. Home has a second one without brightness, turned as the sun,
// whose two shadow maps hold only people and dogs (`home/people_shadow.rs`). Bevy orders lights of
// one kind by their entities, so either of the two may come first.
//
// The game puts this text behind Bevy's shadow shader and light loop and behind the stone's joints;
// the other shaders import it. `color` is a light's colour times its brightness.
fn is_the_sun(color: vec3<f32>) -> bool {
    return any(color > vec3<f32>(0.0));
}
