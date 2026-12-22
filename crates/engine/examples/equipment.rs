//! Generate isolated, reproducible front views for automatic equipment tests.
#[path = "support/server_args.rs"]
mod server_args;
mod support;
use anyhow::{Result, ensure};
use gameart_engine::Engine;
use serde_json::json;
use support::generate;
use uuid::Uuid;

const BASE: &str = "A single original adult fantasy adventurer in a neutral standing pose facing straight towards the viewer. Show the entire body centered on a plain ivory paper background, from the top of the head to both boots, including all equipment with generous empty margins on every side. Detailed stylized painted game character art, fine dark ink outlines, clean flat colors with soft shading.";
const CASES: [(&str, &str, &str); 16] = [
    (
        "outfitter",
        "28432",
        "An adult desert outfitter with curly black hair, short cream jacket and dark grey trousers. Two matching bright blue leather pouches with prominent square golden clasps hang from his belt, one at each hip. Both hands are empty, held away from the belt.",
    ),
    (
        "sunkeeper",
        "28430",
        "An adult sun priest with a bald head and dark brown skin, ivory robes with red trim and a broad leather belt. One upright ceremonial staff in his left hand on the RIGHT side of the image has a large ruby inside a golden sunburst with eight rays above his head. His other hand is empty.",
    ),
    (
        "frostseer",
        "28431",
        "An adult frost seer with a short white braid, deep purple hooded cloak, grey fur collar and silver belt. Her left hand holds one tall black staff planted vertically to the RIGHT of the image with a vivid blue faceted ice crystal crown in a silver setting above her head. Her right hand hangs relaxed and empty.",
    ),
    (
        "lancer",
        "28428",
        "An adult lancer with cropped red hair wearing blue leather armor and tan trousers. One long vertical spear with a pointed silver leaf-shaped blade and a small red tassel is planted beside him in his left hand, on the RIGHT side of the picture. The spear tip is higher than his head. His right hand is empty.",
    ),
    (
        "oracle",
        "28429",
        "An adult oracle with black bobbed hair in a dark green ankle length robe with gold embroidery. Her right hand holds a straight tall wooden staff upright on the LEFT of the image. The staff is topped with a luminous turquoise crystal in an ornate golden ring well above her head. Her left hand is empty.",
    ),
    (
        "vanguard",
        "28427",
        "On the LEFT of the image is a large round red shield with a bright gold sun motif, strapped to the right arm of an adult warrior with curly black hair, dark bronze armor and navy trousers. His empty hand is on the RIGHT of the image.",
    ),
    (
        "warden",
        "28426",
        "An adult female warden with short silver hair and dark steel armor over dark grey trousers and brown boots. She carries a single large crimson red round shield with a golden star in its center on her RIGHT forearm on the LEFT side of the picture. Her other hand is empty.",
    ),
    (
        "shield",
        "28425",
        "An adult sentinel with closely cropped brown hair, a green padded gambeson over chain mail, leather leggings and brown boots. He carries a single round blue shield with a golden sun emblem on his left forearm on the RIGHT of the picture. His right hand is empty.",
    ),
    (
        "alchemist",
        "28423",
        "An adult alchemist with warm tan skin, wavy chestnut hair and a tall pointed purple wizard hat with a broad brim, a gold star pin and a lavender band. Her face is clearly visible under the brim. She wears an ankle length dark violet tunic with gold trim and black leather boots. Her hands are empty.",
    ),
    (
        "officer",
        "28424",
        "An adult marching band officer with short black hair, a clean shaven face and a tall navy shako hat with gold piping, a bright red upright plume and brass badge. Navy jacket with gold buttons, white pants and dark boots. Both hands are visible, empty and at his sides.",
    ),
    (
        "pilot",
        "28422",
        "An adult airship pilot with short black hair. A pair of large round aviation goggles with reflective silver opaque lenses and dark rims completely cover her eyes. Her neutral mouth is visible. She wears a dark brown flying jacket with a white fur collar, charcoal trousers, leather boots and a plain belt. Both hands empty.",
    ),
    (
        "courier",
        "28417",
        "An adult courier with dark curly hair, blue jacket, white trousers, black boots. One large bright red rectangular leather pouch with a gold buckle on the left hip on the RIGHT of the image. Both hands relaxed and empty.",
    ),
    (
        "medic",
        "28418",
        "An adult field medic, long auburn hair, round spectacles, a cream tunic with dark green trim, dark green pants and boots. One bright blue medical case with a white flower emblem hanging from the belt at the right hip on the LEFT of the picture. Empty hands.",
    ),
    (
        "ranger",
        "28419",
        "An adult ranger with short silver hair, dark green coat, brown leather boots and two matching orange utility belt pouches with brass clasps, one on each hip. Relaxed arms with empty hands.",
    ),
    (
        "navigator",
        "28420",
        "An adult navigator with black braided hair, olive linen tunic, charcoal trousers and brown boots. A single rectangular vermilion red leather map case with a brass button hangs on the right hip at the LEFT of the image. The opposite hip is bare. Both hands empty.",
    ),
    (
        "artisan",
        "28421",
        "An adult artisan with a white beard, a short green work jacket, cream trousers and copper goggles. One square cobalt blue tool pouch with a silver clasp on the right hip on the LEFT of the page. Hands empty at his sides.",
    ),
];
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let target = server_args::parse(&mut args)?;
    let requested: Vec<_> = args.collect();
    ensure!(
        requested
            .iter()
            .all(|name| CASES.iter().any(|case| case.0 == name)),
        "unknown equipment case"
    );
    let path = std::env::current_dir()?
        .join(".local/equipment")
        .join(Uuid::new_v4().to_string());
    std::fs::create_dir_all(&path)?;
    println!("{}", path.display());
    let engine = Engine::open(&path)?;
    ensure!(engine.diagnose(target)?.ready);
    let db = &engine.studio;
    for (name, seed, description) in CASES {
        if !requested.is_empty() && !requested.iter().any(|s| s == name) {
            continue;
        }
        let pid = db.create_project(serde_json::from_value(json!({
            "name":name,"genre":"adventure","aspect":"16:9",
            "style":{"palette":"ochre","line":"ink","detail":"paper","lighting":"soft","exclusions":"logos"}
        }))?)?.id;
        println!("CASE {name} {pid}");
        let parent = generate(
            &engine,
            &pid,
            json!({"width":832,"height":1216,"views":[""],"seeds":[seed],
            "prompt":format!("{BASE} {description}")}),
        )?
        .remove(0);

        println!("PNG {}", db.image_path(&pid, &parent.id)?.display());
    }
    Ok(())
}
