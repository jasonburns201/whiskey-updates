//! What Whiskey needs from a graphics card, one by one, in plain words. The
//! game only starts on a card that has the first four; no setting adds them.
//! (Which features to ask for: with thanks to Hyperport's `adapter.rs`,
//! GPL-3.0-or-later, Zetra, github.com/mr-zetra/hyperport.)
use super::{Check, Status};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Features {
    pub shader_model_66: bool,
    pub enhanced_barriers: bool,
    pub binding_tier_3: bool,
    /// The smallest and largest wave size; 0 when unknown.
    pub waves: (u32, u32),
    pub mesh_shaders: bool,
    /// 0, 10, 11 or 12.
    pub ray_tracing: u32,
}

pub(crate) fn check(card: &str, features: Option<Features>) -> Check {
    const TITLE: &str = "What this card can do";
    let make = |status, detail| Check::new("card", TITLE, status, detail);
    let Some(f) = features else {
        return make(
            Status::Bad,
            format!("{card} cannot start DirectX 12 the way Whiskey needs it. Update the graphics driver first. If this stays, the card is too old for the game."),
        );
    };
    let waves = f.waves == (0, 0) || (f.waves.0 <= 32 && f.waves.1 >= 32);
    let has = |yes: bool| if yes { "yes" } else { "NO" };
    let list = format!(
        "Shader Model 6.6: {}. Enhanced barriers: {}. Resource binding tier 3: {}. 32-lane waves: {}. Mesh shaders: {}. Hardware ray tracing: {}.",
        has(f.shader_model_66), has(f.enhanced_barriers), has(f.binding_tier_3), has(waves), has(f.mesh_shaders),
        if f.ray_tracing == 0 { "NO".to_owned() } else { format!("yes, {}.{}", f.ray_tracing / 10, f.ray_tracing % 10) }
    );
    if !(f.shader_model_66 && f.enhanced_barriers && f.binding_tier_3 && waves) {
        make(Status::Bad, format!("{card} lacks something the game cannot start without. Update the graphics driver first: it can add some of these. {list}"))
    } else if !f.mesh_shaders || f.ray_tracing == 0 {
        make(Status::Warn, format!("{card} can start the game, but not show all of it: expect missing objects or wrong lighting. {list}"))
    } else {
        make(Status::Ok, format!("{card} has everything Whiskey needs. {list}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Features = Features {
        shader_model_66: true,
        enhanced_barriers: true,
        binding_tier_3: true,
        waves: (32, 32),
        mesh_shaders: true,
        ray_tracing: 11,
    };

    #[test]
    fn a_card_is_judged_by_what_it_lacks() {
        let ok = check("RTX", Some(ALL));
        assert!(ok.status == Status::Ok && ok.detail.contains("Hardware ray tracing: yes, 1.1"));
        let old = check("GTX", Some(Features { mesh_shaders: false, ray_tracing: 0, ..ALL }));
        assert!(old.status == Status::Warn && old.detail.contains("Mesh shaders: NO"));
        for lacking in [
            Features { shader_model_66: false, ..ALL },
            Features { enhanced_barriers: false, ..ALL },
            Features { binding_tier_3: false, ..ALL },
            Features { waves: (4, 16), ..ALL },
        ] {
            assert!(check("Old", Some(lacking)).status == Status::Bad);
        }
        assert!(check("RX", Some(Features { waves: (32, 64), ..ALL })).status == Status::Ok);
        assert!(check("None", None).status == Status::Bad);
    }
}
