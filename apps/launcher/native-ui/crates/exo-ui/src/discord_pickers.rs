use crate::discord::DcFocus;
use crate::discord::avatar_box;
use crate::discord_chat_state::{
    ExpressionTab, GifTab, SlashCommandEntry, active_mention_token, flatten_slash_commands,
};
use crate::discord_threads::{
    dc_finish_modal, dc_modal_footer, dc_modal_header_bar, dc_modal_size, dc_scroll_fade,
    dc_window_bounds,
};
use crate::state::{AppState, HostStatus, RemoteImageStatus};
use exo_kit::IdlePlaceholder;
use exo_kit::{
    BG, Btn, Chip, DISABLED_ALPHA, ExoScrollBar, FG, Ground, IconBtn, MOTION_IN, MOTION_OUT,
    Material, PRESS_SCALE, RADIUS_PILL, RADIUS_SMALL, ROW_PRESS_SCALE, TRANSPARENT, bad, chip_row,
    compact_scroll_fade, fg_secondary, good, hairline, hover_fill, icon_clock, icon_close,
    icon_hash, icon_plus, icon_star, icon_star_filled, icon_trash, material, modal_host,
    placeholder_fill, pressed_fill, scaled, selected_fill, switch_pill_keyed, type_body,
    type_control, type_detail, type_label, type_section,
};
use exo_rpc::{DiscordGif, DiscordMessage, DiscordReaction};
use rune::{
    Color, Cursor, El, GrowthSpec, Key, PlayerState, ScrollSpec, SpringPair, SurfaceFit, TextEdit,
    TextStyle, Transition, canvas, col, edit_access, el, row, text, text_input,
};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::LazyLock;

const PICKER_INSET_R: f32 = 16.0;
const PICKER_PAD: f32 = 17.0;
const PICKER_GAP: f32 = 13.0;
const PICKER_TAB_H: f32 = 30.0;
const PICKER_SEARCH_W: f32 = 262.0;
const PICKER_SEARCH_H: f32 = 38.0;
const EMOJI_CELL: f32 = 48.0;
const NEW_EMOJI_FALLBACK: &str = "grinning";
const PICKER_FOOTER_H: f32 = 30.0;
const EMOJI_GLYPH: f32 = 34.0;

fn picker_pop_transition() -> Transition {
    let enter = Transition::offset(0.0, 6.0).combined(Transition::opacity());
    let exit = Transition::offset(0.0, 4.0).combined(Transition::opacity());
    Transition::asymmetric(enter, exit).springs(SpringPair::new(MOTION_IN, MOTION_OUT))
}

pub const UNICODE_EMOJI_GROUPS: &[(&str, &[(&str, &str)])] = &[
    (
        "Smileys and people",
        &[
            ("grinning", "😀"),
            ("smiley", "😃"),
            ("smile", "😄"),
            ("grin", "😁"),
            ("laughing", "😆"),
            ("sweat_smile", "😅"),
            ("rofl", "🤣"),
            ("face_with_tears_of_joy", "😂"),
            ("slightly_smiling_face", "🙂"),
            ("upside_down", "🙃"),
            ("melting_face", "🫠"),
            ("wink", "😉"),
            ("blush", "😊"),
            ("innocent", "😇"),
            ("smiling_face_with_3_hearts", "🥰"),
            ("smiling_face_with_heart_eyes", "😍"),
            ("star_struck", "🤩"),
            ("kissing_heart", "😘"),
            ("kissing", "😗"),
            ("relaxed", "☺️"),
            ("kissing_closed_eyes", "😚"),
            ("kissing_smiling_eyes", "😙"),
            ("smiling_face_with_tear", "🥲"),
            ("face_savoring_food", "😋"),
            ("face_with_tongue", "😛"),
            ("stuck_out_tongue_winking_eye", "😜"),
            ("zany_face", "🤪"),
            ("stuck_out_tongue_closed_eyes", "😝"),
            ("money_mouth", "🤑"),
            ("hugging", "🤗"),
            ("face_with_hand_over_mouth", "🤭"),
            ("face_with_open_eyes_and_hand_over_mouth", "🫢"),
            ("face_with_peeking_eye", "🫣"),
            ("shushing_face", "🤫"),
            ("thinking", "🤔"),
            ("saluting_face", "🫡"),
            ("zipper_mouth", "🤐"),
            ("face_with_raised_eyebrow", "🤨"),
            ("neutral_face", "😐"),
            ("expressionless_face", "😑"),
            ("face_without_mouth", "😶"),
            ("dotted_line_face", "🫥"),
            ("face_in_clouds", "😶‍🌫️"),
            ("smirk", "😏"),
            ("unamused", "😒"),
            ("rolling_eyes", "🙄"),
            ("grimacing", "😬"),
            ("face_exhaling", "😮‍💨"),
            ("lying_face", "🤥"),
            ("shaking_face", "🫨"),
            ("head_shaking_horizontally", "🙂‍↔️"),
            ("head_shaking_vertically", "🙂‍↕️"),
            ("relieved", "😌"),
            ("pensive", "😔"),
            ("sleepy", "😪"),
            ("drooling_face", "🤤"),
            ("sleeping", "😴"),
            ("face_with_bags_under_eyes", "🫩"),
            ("face_with_medical_mask", "😷"),
            ("face_with_thermometer", "🤒"),
            ("head_bandage", "🤕"),
            ("nauseated_face", "🤢"),
            ("face_vomiting", "🤮"),
            ("sneezing_face", "🤧"),
            ("hot_face", "🥵"),
            ("cold_face", "🥶"),
            ("woozy_face", "🥴"),
            ("face_with_crossed_out_eyes", "😵"),
            ("face_with_spiral_eyes", "😵‍💫"),
            ("exploding_head", "🤯"),
            ("cowboy", "🤠"),
            ("partying_face", "🥳"),
            ("disguised_face", "🥸"),
            ("sunglasses", "😎"),
            ("nerd_face", "🤓"),
            ("face_with_monocle", "🧐"),
            ("confused", "😕"),
            ("face_with_diagonal_mouth", "🫤"),
            ("worried", "😟"),
            ("slight_frown", "🙁"),
            ("frowning2", "☹️"),
            ("open_mouth", "😮"),
            ("hushed_face", "😯"),
            ("astonished_face", "😲"),
            ("flushed", "😳"),
            ("pleading_face", "🥺"),
            ("face_holding_back_tears", "🥹"),
            ("frowning", "😦"),
            ("anguished", "😧"),
            ("fearful", "😨"),
            ("anxious_face_with_sweat", "😰"),
            ("sad_but_relieved_face", "😥"),
            ("cry", "😢"),
            ("sob", "😭"),
            ("scream", "😱"),
            ("confounded", "😖"),
            ("persevere", "😣"),
            ("disappointed", "😞"),
            ("downcast_face_with_sweat", "😓"),
            ("weary_face", "😩"),
            ("tired_face", "😫"),
            ("yawning_face", "🥱"),
            ("triumph", "😤"),
            ("rage", "😡"),
            ("angry", "😠"),
            ("face_with_symbols_over_mouth", "🤬"),
            ("smiling_face_with_horns", "😈"),
            ("angry_face_with_horns", "👿"),
            ("skull", "💀"),
            ("skull_crossbones", "☠️"),
            ("poop", "💩"),
            ("clown", "🤡"),
            ("japanese_ogre", "👹"),
            ("japanese_goblin", "👺"),
            ("ghost", "👻"),
            ("alien", "👽"),
            ("space_invader", "👾"),
            ("robot", "🤖"),
            ("smiley_cat", "😺"),
            ("smile_cat", "😸"),
            ("joy_cat", "😹"),
            ("heart_eyes_cat", "😻"),
            ("cat_with_wry_smile", "😼"),
            ("kissing_cat", "😽"),
            ("scream_cat", "🙀"),
            ("crying_cat_face", "😿"),
            ("pouting_cat", "😾"),
            ("see_no_evil", "🙈"),
            ("hear_no_evil", "🙉"),
            ("speak_no_evil", "🙊"),
            ("love_letter", "💌"),
            ("heart_with_arrow", "💘"),
            ("gift_heart", "💝"),
            ("sparkling_heart", "💖"),
            ("heartpulse", "💗"),
            ("heartbeat", "💓"),
            ("revolving_hearts", "💞"),
            ("two_hearts", "💕"),
            ("heart_decoration", "💟"),
            ("heart_exclamation", "❣️"),
            ("broken_heart", "💔"),
            ("heart_on_fire", "❤️‍🔥"),
            ("mending_heart", "❤️‍🩹"),
            ("heart", "❤️"),
            ("pink_heart", "🩷"),
            ("orange_heart", "🧡"),
            ("yellow_heart", "💛"),
            ("green_heart", "💚"),
            ("blue_heart", "💙"),
            ("light_blue_heart", "🩵"),
            ("purple_heart", "💜"),
            ("brown_heart", "🤎"),
            ("black_heart", "🖤"),
            ("grey_heart", "🩶"),
            ("white_heart", "🤍"),
            ("kiss_mark", "💋"),
            ("100", "💯"),
            ("anger", "💢"),
            ("boom", "💥"),
            ("dizzy", "💫"),
            ("sweat_drops", "💦"),
            ("dash", "💨"),
            ("hole", "🕳️"),
            ("speech_balloon", "💬"),
            ("eye_in_speech_bubble", "👁️‍🗨️"),
            ("speech_left", "🗨️"),
            ("anger_right", "🗯️"),
            ("thought_balloon", "💭"),
            ("zzz", "💤"),
            ("wave", "👋"),
            ("raised_back_of_hand", "🤚"),
            ("hand_with_fingers_splayed", "🖐️"),
            ("raised_hand", "✋"),
            ("vulcan", "🖖"),
            ("rightwards_hand", "🫱"),
            ("leftwards_hand", "🫲"),
            ("palm_down_hand", "🫳"),
            ("palm_up_hand", "🫴"),
            ("leftwards_pushing_hand", "🫷"),
            ("rightwards_pushing_hand", "🫸"),
            ("ok_hand", "👌"),
            ("pinched_fingers", "🤌"),
            ("pinching_hand", "🤏"),
            ("victory_hand", "✌️"),
            ("fingers_crossed", "🤞"),
            ("hand_with_index_finger_and_thumb_crossed", "🫰"),
            ("love_you_gesture", "🤟"),
            ("sign_of_the_horns", "🤘"),
            ("call_me", "🤙"),
            ("point_left", "👈"),
            ("point_right", "👉"),
            ("point_up_2", "👆"),
            ("middle_finger", "🖕"),
            ("point_down", "👇"),
            ("index_pointing_up", "☝️"),
            ("index_pointing_at_the_viewer", "🫵"),
            ("thumbsup", "👍"),
            ("thumbsdown", "👎"),
            ("fist", "✊"),
            ("punch", "👊"),
            ("left_facing_fist", "🤛"),
            ("right_facing_fist", "🤜"),
            ("clapping_hands", "👏"),
            ("raising_hands", "🙌"),
            ("heart_hands", "🫶"),
            ("open_hands", "👐"),
            ("palms_up_together", "🤲"),
            ("handshake", "🤝"),
            ("pray", "🙏"),
            ("writing_hand", "✍️"),
            ("nail_polish", "💅"),
            ("selfie", "🤳"),
            ("muscle", "💪"),
            ("mechanical_arm", "🦾"),
            ("mechanical_leg", "🦿"),
            ("leg", "🦵"),
            ("foot", "🦶"),
            ("ear", "👂"),
            ("ear_with_hearing_aid", "🦻"),
            ("nose", "👃"),
            ("brain", "🧠"),
            ("anatomical_heart", "🫀"),
            ("lungs", "🫁"),
            ("tooth", "🦷"),
            ("bone", "🦴"),
            ("eyes", "👀"),
            ("eye", "👁️"),
            ("tongue", "👅"),
            ("lips", "👄"),
            ("biting_lip", "🫦"),
            ("baby", "👶"),
            ("child", "🧒"),
            ("boy", "👦"),
            ("girl", "👧"),
            ("person", "🧑"),
            ("person_blond_hair", "👱"),
            ("man", "👨"),
            ("bearded_person", "🧔"),
            ("man_beard", "🧔‍♂️"),
            ("woman_beard", "🧔‍♀️"),
            ("man_red_haired", "👨‍🦰"),
            ("man_curly_haired", "👨‍🦱"),
            ("man_white_hair", "👨‍🦳"),
            ("man_bald", "👨‍🦲"),
            ("woman", "👩"),
            ("woman_red_haired", "👩‍🦰"),
            ("person_red_hair", "🧑‍🦰"),
            ("woman_curly_haired", "👩‍🦱"),
            ("person_curly_hair", "🧑‍🦱"),
            ("woman_white_haired", "👩‍🦳"),
            ("person_white_hair", "🧑‍🦳"),
            ("woman_bald", "👩‍🦲"),
            ("person_bald", "🧑‍🦲"),
            ("blond_haired_woman", "👱‍♀️"),
            ("blond_haired_man", "👱‍♂️"),
            ("older_adult", "🧓"),
            ("older_man", "👴"),
            ("older_woman", "👵"),
            ("person_frowning", "🙍"),
            ("man_frowning", "🙍‍♂️"),
            ("woman_frowning", "🙍‍♀️"),
            ("person_pouting", "🙎"),
            ("man_pouting", "🙎‍♂️"),
            ("woman_pouting", "🙎‍♀️"),
            ("person_gesturing_no", "🙅"),
            ("man_gesturing_no", "🙅‍♂️"),
            ("woman_gesturing_no", "🙅‍♀️"),
            ("person_gesturing_ok", "🙆"),
            ("man_gesturing_ok", "🙆‍♂️"),
            ("woman_gesturing_ok", "🙆‍♀️"),
            ("person_tipping_hand", "💁"),
            ("man_tipping_hand", "💁‍♂️"),
            ("woman_tipping_hand", "💁‍♀️"),
            ("person_raising_hand", "🙋"),
            ("man_raising_hand", "🙋‍♂️"),
            ("woman_raising_hand", "🙋‍♀️"),
            ("deaf_person", "🧏"),
            ("deaf_man", "🧏‍♂️"),
            ("deaf_woman", "🧏‍♀️"),
            ("person_bowing", "🙇"),
            ("man_bowing", "🙇‍♂️"),
            ("woman_bowing", "🙇‍♀️"),
            ("person_facepalming", "🤦"),
            ("man_facepalming", "🤦‍♂️"),
            ("woman_facepalming", "🤦‍♀️"),
            ("person_shrugging", "🤷"),
            ("man_shrugging", "🤷‍♂️"),
            ("woman_shrugging", "🤷‍♀️"),
            ("health_worker", "🧑‍⚕️"),
            ("man_health_worker", "👨‍⚕️"),
            ("woman_health_worker", "👩‍⚕️"),
            ("student", "🧑‍🎓"),
            ("man_student", "👨‍🎓"),
            ("woman_student", "👩‍🎓"),
            ("teacher", "🧑‍🏫"),
            ("man_teacher", "👨‍🏫"),
            ("woman_teacher", "👩‍🏫"),
            ("judge", "🧑‍⚖️"),
            ("man_judge", "👨‍⚖️"),
            ("woman_judge", "👩‍⚖️"),
            ("farmer", "🧑‍🌾"),
            ("man_farmer", "👨‍🌾"),
            ("woman_farmer", "👩‍🌾"),
            ("cook", "🧑‍🍳"),
            ("man_cook", "👨‍🍳"),
            ("woman_cook", "👩‍🍳"),
            ("mechanic", "🧑‍🔧"),
            ("man_mechanic", "👨‍🔧"),
            ("woman_mechanic", "👩‍🔧"),
            ("factory_worker", "🧑‍🏭"),
            ("man_factory_worker", "👨‍🏭"),
            ("woman_factory_worker", "👩‍🏭"),
            ("office_worker", "🧑‍💼"),
            ("man_office_worker", "👨‍💼"),
            ("woman_office_worker", "👩‍💼"),
            ("scientist", "🧑‍🔬"),
            ("man_scientist", "👨‍🔬"),
            ("woman_scientist", "👩‍🔬"),
            ("technologist", "🧑‍💻"),
            ("man_technologist", "👨‍💻"),
            ("woman_technologist", "👩‍💻"),
            ("singer", "🧑‍🎤"),
            ("man_singer", "👨‍🎤"),
            ("woman_singer", "👩‍🎤"),
            ("artist", "🧑‍🎨"),
            ("man_artist", "👨‍🎨"),
            ("woman_artist", "👩‍🎨"),
            ("pilot", "🧑‍✈️"),
            ("man_pilot", "👨‍✈️"),
            ("woman_pilot", "👩‍✈️"),
            ("astronaut", "🧑‍🚀"),
            ("man_astronaut", "👨‍🚀"),
            ("woman_astronaut", "👩‍🚀"),
            ("firefighter", "🧑‍🚒"),
            ("man_firefighter", "👨‍🚒"),
            ("woman_firefighter", "👩‍🚒"),
            ("police_officer", "👮"),
            ("man_police_officer", "👮‍♂️"),
            ("woman_police_officer", "👮‍♀️"),
            ("detective", "🕵️"),
            ("man_detective", "🕵️‍♂️"),
            ("woman_detective", "🕵️‍♀️"),
            ("guard", "💂"),
            ("man_guard", "💂‍♂️"),
            ("woman_guard", "💂‍♀️"),
            ("ninja", "🥷"),
            ("construction_worker", "👷"),
            ("man_construction_worker", "👷‍♂️"),
            ("woman_construction_worker", "👷‍♀️"),
            ("person_with_crown", "🫅"),
            ("prince", "🤴"),
            ("princess", "👸"),
            ("person_wearing_turban", "👳"),
            ("man_wearing_turban", "👳‍♂️"),
            ("woman_wearing_turban", "👳‍♀️"),
            ("person_with_skullcap", "👲"),
            ("woman_with_headscarf", "🧕"),
            ("person_in_tuxedo", "🤵"),
            ("man_in_tuxedo", "🤵‍♂️"),
            ("woman_in_tuxedo", "🤵‍♀️"),
            ("person_with_veil", "👰"),
            ("man_with_veil", "👰‍♂️"),
            ("woman_with_veil", "👰‍♀️"),
            ("pregnant_woman", "🤰"),
            ("pregnant_man", "🫃"),
            ("pregnant_person", "🫄"),
            ("breast_feeding", "🤱"),
            ("woman_feeding_baby", "👩‍🍼"),
            ("man_feeding_baby", "👨‍🍼"),
            ("person_feeding_baby", "🧑‍🍼"),
            ("baby_angel", "👼"),
            ("santa_claus", "🎅"),
            ("mrs_claus", "🤶"),
            ("mx_claus", "🧑‍🎄"),
            ("superhero", "🦸"),
            ("man_superhero", "🦸‍♂️"),
            ("woman_superhero", "🦸‍♀️"),
            ("supervillain", "🦹"),
            ("man_supervillain", "🦹‍♂️"),
            ("woman_supervillain", "🦹‍♀️"),
            ("mage", "🧙"),
            ("man_mage", "🧙‍♂️"),
            ("woman_mage", "🧙‍♀️"),
            ("fairy", "🧚"),
            ("man_fairy", "🧚‍♂️"),
            ("woman_fairy", "🧚‍♀️"),
            ("vampire", "🧛"),
            ("man_vampire", "🧛‍♂️"),
            ("woman_vampire", "🧛‍♀️"),
            ("merperson", "🧜"),
            ("merman", "🧜‍♂️"),
            ("mermaid", "🧜‍♀️"),
            ("elf", "🧝"),
            ("man_elf", "🧝‍♂️"),
            ("woman_elf", "🧝‍♀️"),
            ("genie", "🧞"),
            ("man_genie", "🧞‍♂️"),
            ("woman_genie", "🧞‍♀️"),
            ("zombie", "🧟"),
            ("man_zombie", "🧟‍♂️"),
            ("woman_zombie", "🧟‍♀️"),
            ("troll", "🧌"),
            ("person_getting_massage", "💆"),
            ("man_getting_massage", "💆‍♂️"),
            ("woman_getting_face_massage", "💆‍♀️"),
            ("person_getting_haircut", "💇"),
            ("man_getting_haircut", "💇‍♂️"),
            ("woman_getting_haircut", "💇‍♀️"),
            ("person_walking", "🚶"),
            ("man_walking", "🚶‍♂️"),
            ("woman_walking", "🚶‍♀️"),
            ("person_walking_facing_right", "🚶‍➡️"),
            ("woman_walking_facing_right", "🚶‍♀️‍➡️"),
            ("man_walking_facing_right", "🚶‍♂️‍➡️"),
            ("person_standing", "🧍"),
            ("man_standing", "🧍‍♂️"),
            ("woman_standing", "🧍‍♀️"),
            ("person_kneeling", "🧎"),
            ("man_kneeling", "🧎‍♂️"),
            ("woman_kneeling", "🧎‍♀️"),
            ("person_kneeling_facing_right", "🧎‍➡️"),
            ("woman_kneeling_facing_right", "🧎‍♀️‍➡️"),
            ("man_kneeling_facing_right", "🧎‍♂️‍➡️"),
            ("person_with_probing_cane", "🧑‍🦯"),
            ("person_with_white_cane_facing_right", "🧑‍🦯‍➡️"),
            ("man_with_white_cane", "👨‍🦯"),
            ("man_with_white_cane_facing_right", "👨‍🦯‍➡️"),
            ("woman_with_white_cane", "👩‍🦯"),
            ("woman_with_white_cane_facing_right", "👩‍🦯‍➡️"),
            ("person_in_motorized_wheelchair", "🧑‍🦼"),
            ("person_in_motorized_wheelchair_facing_right", "🧑‍🦼‍➡️"),
            ("man_in_motorized_wheelchair", "👨‍🦼"),
            ("man_in_motorized_wheelchair_facing_right", "👨‍🦼‍➡️"),
            ("woman_in_motorized_wheelchair", "👩‍🦼"),
            ("woman_in_motorized_wheelchair_facing_right", "👩‍🦼‍➡️"),
            ("person_in_manual_wheelchair", "🧑‍🦽"),
            ("person_in_manual_wheelchair_facing_right", "🧑‍🦽‍➡️"),
            ("man_in_manual_wheelchair", "👨‍🦽"),
            ("man_in_manual_wheelchair_facing_right", "👨‍🦽‍➡️"),
            ("woman_in_manual_wheelchair", "👩‍🦽"),
            ("woman_in_manual_wheelchair_facing_right", "👩‍🦽‍➡️"),
            ("person_running", "🏃"),
            ("man_running", "🏃‍♂️"),
            ("woman_running", "🏃‍♀️"),
            ("person_running_facing_right", "🏃‍➡️"),
            ("woman_running_facing_right", "🏃‍♀️‍➡️"),
            ("man_running_facing_right", "🏃‍♂️‍➡️"),
            ("dancer", "💃"),
            ("man_dancing", "🕺"),
            ("levitate", "🕴️"),
            ("people_with_bunny_ears_partying", "👯"),
            ("men_with_bunny_ears_partying", "👯‍♂️"),
            ("women_with_bunny_ears", "👯‍♀️"),
            ("person_in_steamy_room", "🧖"),
            ("man_in_steamy_room", "🧖‍♂️"),
            ("woman_in_steamy_room", "🧖‍♀️"),
            ("person_climbing", "🧗"),
            ("man_climbing", "🧗‍♂️"),
            ("woman_climbing", "🧗‍♀️"),
            ("person_fencing", "🤺"),
            ("horse_racing", "🏇"),
            ("skier", "⛷️"),
            ("snowboarder", "🏂"),
            ("person_golfing", "🏌️"),
            ("man_golfing", "🏌️‍♂️"),
            ("woman_golfing", "🏌️‍♀️"),
            ("person_surfing", "🏄"),
            ("man_surfing", "🏄‍♂️"),
            ("woman_surfing", "🏄‍♀️"),
            ("person_rowing_boat", "🚣"),
            ("man_rowing_boat", "🚣‍♂️"),
            ("woman_rowing_boat", "🚣‍♀️"),
            ("person_swimming", "🏊"),
            ("man_swimming", "🏊‍♂️"),
            ("woman_swimming", "🏊‍♀️"),
            ("person_bouncing_ball", "⛹️"),
            ("man_bouncing_ball", "⛹️‍♂️"),
            ("woman_bouncing_ball", "⛹️‍♀️"),
            ("person_lifting_weights", "🏋️"),
            ("man_lifting_weights", "🏋️‍♂️"),
            ("woman_lifting_weights", "🏋️‍♀️"),
            ("person_biking", "🚴"),
            ("man_biking", "🚴‍♂️"),
            ("woman_biking", "🚴‍♀️"),
            ("person_mountain_biking", "🚵"),
            ("man_mountain_biking", "🚵‍♂️"),
            ("woman_mountain_biking", "🚵‍♀️"),
            ("person_doing_cartwheel", "🤸"),
            ("man_cartwheeling", "🤸‍♂️"),
            ("woman_cartwheeling", "🤸‍♀️"),
            ("people_wrestling", "🤼"),
            ("men_wrestling", "🤼‍♂️"),
            ("women_wrestling", "🤼‍♀️"),
            ("person_playing_water_polo", "🤽"),
            ("man_playing_water_polo", "🤽‍♂️"),
            ("woman_playing_water_polo", "🤽‍♀️"),
            ("person_playing_handball", "🤾"),
            ("man_playing_handball", "🤾‍♂️"),
            ("woman_playing_handball", "🤾‍♀️"),
            ("person_juggling", "🤹"),
            ("man_juggling", "🤹‍♂️"),
            ("woman_juggling", "🤹‍♀️"),
            ("person_in_lotus_position", "🧘"),
            ("man_in_lotus_position", "🧘‍♂️"),
            ("woman_in_lotus_position", "🧘‍♀️"),
            ("bath", "🛀"),
            ("sleeping_accommodation", "🛌"),
            ("people_holding_hands", "🧑‍🤝‍🧑"),
            ("women_holding_hands", "👭"),
            ("woman_and_man_holding_hands", "👫"),
            ("two_men_holding_hands", "👬"),
            ("couplekiss", "💏"),
            ("kiss_woman_man", "👩‍❤️‍💋‍👨"),
            ("kiss_mm", "👨‍❤️‍💋‍👨"),
            ("kiss_ww", "👩‍❤️‍💋‍👩"),
            ("couple_with_heart", "💑"),
            ("couple_with_heart_woman_man", "👩‍❤️‍👨"),
            ("couple_with_heart_man_man", "👨‍❤️‍👨"),
            ("couple_ww", "👩‍❤️‍👩"),
            ("family_man_woman_boy", "👨‍👩‍👦"),
            ("family_mwg", "👨‍👩‍👧"),
            ("family_mwgb", "👨‍👩‍👧‍👦"),
            ("family_mwbb", "👨‍👩‍👦‍👦"),
            ("family_mwgg", "👨‍👩‍👧‍👧"),
            ("family_man_man_boy", "👨‍👨‍👦"),
            ("family_man_man_girl", "👨‍👨‍👧"),
            ("family_mmgb", "👨‍👨‍👧‍👦"),
            ("family_mmbb", "👨‍👨‍👦‍👦"),
            ("family_mmgg", "👨‍👨‍👧‍👧"),
            ("family_wwb", "👩‍👩‍👦"),
            ("family_wwg", "👩‍👩‍👧"),
            ("family_wwgb", "👩‍👩‍👧‍👦"),
            ("family_woman_woman_boy_boy", "👩‍👩‍👦‍👦"),
            ("family_woman_woman_girl_girl", "👩‍👩‍👧‍👧"),
            ("family_man_boy", "👨‍👦"),
            ("family_man_boy_boy", "👨‍👦‍👦"),
            ("family_man_girl", "👨‍👧"),
            ("family_man_girl_boy", "👨‍👧‍👦"),
            ("family_man_girl_girl", "👨‍👧‍👧"),
            ("family_woman_boy", "👩‍👦"),
            ("family_woman_boy_boy", "👩‍👦‍👦"),
            ("family_woman_girl", "👩‍👧"),
            ("family_woman_girl_boy", "👩‍👧‍👦"),
            ("family_woman_girl_girl", "👩‍👧‍👧"),
            ("speaking_head", "🗣️"),
            ("bust_in_silhouette", "👤"),
            ("busts_in_silhouette", "👥"),
            ("people_hugging", "🫂"),
            ("family", "👪"),
            ("family_adult_adult_child", "🧑‍🧑‍🧒"),
            ("family_adult_adult_child_child", "🧑‍🧑‍🧒‍🧒"),
            ("family_adult_child", "🧑‍🧒"),
            ("family_adult_child_child", "🧑‍🧒‍🧒"),
            ("footprints", "👣"),
            ("fingerprint", "🫆"),
        ],
    ),
    (
        "Animals and nature",
        &[
            ("monkey_face", "🐵"),
            ("monkey", "🐒"),
            ("gorilla", "🦍"),
            ("orangutan", "🦧"),
            ("dog", "🐶"),
            ("dog2", "🐕"),
            ("guide_dog", "🦮"),
            ("service_dog", "🐕‍🦺"),
            ("poodle", "🐩"),
            ("wolf", "🐺"),
            ("fox", "🦊"),
            ("raccoon", "🦝"),
            ("cat", "🐱"),
            ("cat2", "🐈"),
            ("black_cat", "🐈‍⬛"),
            ("lion", "🦁"),
            ("tiger", "🐯"),
            ("tiger2", "🐅"),
            ("leopard", "🐆"),
            ("horse", "🐴"),
            ("moose", "🫎"),
            ("donkey", "🫏"),
            ("horse_2", "🐎"),
            ("unicorn", "🦄"),
            ("zebra", "🦓"),
            ("deer", "🦌"),
            ("bison", "🦬"),
            ("cow", "🐮"),
            ("ox", "🐂"),
            ("water_buffalo", "🐃"),
            ("cow_2", "🐄"),
            ("pig_face", "🐷"),
            ("pig2", "🐖"),
            ("boar", "🐗"),
            ("pig_nose", "🐽"),
            ("ram", "🐏"),
            ("sheep", "🐑"),
            ("goat", "🐐"),
            ("camel", "🐪"),
            ("two_hump_camel", "🐫"),
            ("llama", "🦙"),
            ("giraffe", "🦒"),
            ("elephant", "🐘"),
            ("mammoth", "🦣"),
            ("rhino", "🦏"),
            ("hippopotamus", "🦛"),
            ("mouse_face", "🐭"),
            ("mouse", "🐁"),
            ("rat", "🐀"),
            ("hamster", "🐹"),
            ("rabbit", "🐰"),
            ("rabbit2", "🐇"),
            ("chipmunk", "🐿️"),
            ("beaver", "🦫"),
            ("hedgehog", "🦔"),
            ("bat", "🦇"),
            ("bear", "🐻"),
            ("polar_bear", "🐻‍❄️"),
            ("koala", "🐨"),
            ("panda_face", "🐼"),
            ("sloth", "🦥"),
            ("otter", "🦦"),
            ("skunk", "🦨"),
            ("kangaroo", "🦘"),
            ("badger", "🦡"),
            ("feet", "🐾"),
            ("turkey", "🦃"),
            ("chicken", "🐔"),
            ("rooster", "🐓"),
            ("hatching_chick", "🐣"),
            ("baby_chick", "🐤"),
            ("front_facing_baby_chick", "🐥"),
            ("bird", "🐦"),
            ("penguin", "🐧"),
            ("dove", "🕊️"),
            ("eagle", "🦅"),
            ("duck", "🦆"),
            ("swan", "🦢"),
            ("owl", "🦉"),
            ("dodo", "🦤"),
            ("feather", "🪶"),
            ("flamingo", "🦩"),
            ("peacock", "🦚"),
            ("parrot", "🦜"),
            ("wing", "🪽"),
            ("black_bird", "🐦‍⬛"),
            ("goose", "🪿"),
            ("phoenix", "🐦‍🔥"),
            ("frog", "🐸"),
            ("crocodile", "🐊"),
            ("turtle", "🐢"),
            ("lizard", "🦎"),
            ("snake", "🐍"),
            ("dragon_face", "🐲"),
            ("dragon", "🐉"),
            ("sauropod", "🦕"),
            ("t_rex", "🦖"),
            ("whale", "🐳"),
            ("whale2", "🐋"),
            ("dolphin", "🐬"),
            ("seal", "🦭"),
            ("fish", "🐟"),
            ("tropical_fish", "🐠"),
            ("blowfish", "🐡"),
            ("shark", "🦈"),
            ("octopus", "🐙"),
            ("shell", "🐚"),
            ("coral", "🪸"),
            ("jellyfish", "🪼"),
            ("crab", "🦀"),
            ("lobster", "🦞"),
            ("shrimp", "🦐"),
            ("squid", "🦑"),
            ("oyster", "🦪"),
            ("snail", "🐌"),
            ("butterfly", "🦋"),
            ("bug", "🐛"),
            ("ant", "🐜"),
            ("bee", "🐝"),
            ("beetle", "🪲"),
            ("lady_beetle", "🐞"),
            ("cricket", "🦗"),
            ("cockroach", "🪳"),
            ("spider", "🕷️"),
            ("spider_web", "🕸️"),
            ("scorpion", "🦂"),
            ("mosquito", "🦟"),
            ("fly", "🪰"),
            ("worm", "🪱"),
            ("microbe", "🦠"),
            ("bouquet", "💐"),
            ("cherry_blossom", "🌸"),
            ("white_flower", "💮"),
            ("lotus", "🪷"),
            ("rosette", "🏵️"),
            ("rose", "🌹"),
            ("wilted_flower", "🥀"),
            ("hibiscus", "🌺"),
            ("sunflower", "🌻"),
            ("blossom", "🌼"),
            ("tulip", "🌷"),
            ("hyacinth", "🪻"),
            ("seedling", "🌱"),
            ("potted_plant", "🪴"),
            ("evergreen_tree", "🌲"),
            ("deciduous_tree", "🌳"),
            ("palm_tree", "🌴"),
            ("cactus", "🌵"),
            ("ear_of_rice", "🌾"),
            ("herb", "🌿"),
            ("shamrock", "☘️"),
            ("four_leaf_clover", "🍀"),
            ("maple_leaf", "🍁"),
            ("fallen_leaf", "🍂"),
            ("leaves", "🍃"),
            ("empty_nest", "🪹"),
            ("nest_with_eggs", "🪺"),
            ("mushroom", "🍄"),
            ("leafless_tree", "🪾"),
        ],
    ),
    (
        "Food and drink",
        &[
            ("grapes", "🍇"),
            ("melon", "🍈"),
            ("watermelon", "🍉"),
            ("tangerine", "🍊"),
            ("lemon", "🍋"),
            ("lime", "🍋‍🟩"),
            ("banana", "🍌"),
            ("pineapple", "🍍"),
            ("mango", "🥭"),
            ("apple", "🍎"),
            ("green_apple", "🍏"),
            ("pear", "🍐"),
            ("peach", "🍑"),
            ("cherries", "🍒"),
            ("strawberry", "🍓"),
            ("blueberries", "🫐"),
            ("kiwi", "🥝"),
            ("tomato", "🍅"),
            ("olive", "🫒"),
            ("coconut", "🥥"),
            ("avocado", "🥑"),
            ("eggplant", "🍆"),
            ("potato", "🥔"),
            ("carrot", "🥕"),
            ("corn", "🌽"),
            ("hot_pepper", "🌶️"),
            ("bell_pepper", "🫑"),
            ("cucumber", "🥒"),
            ("leafy_green", "🥬"),
            ("broccoli", "🥦"),
            ("garlic", "🧄"),
            ("onion", "🧅"),
            ("peanuts", "🥜"),
            ("beans", "🫘"),
            ("chestnut", "🌰"),
            ("ginger_root", "🫚"),
            ("pea_pod", "🫛"),
            ("brown_mushroom", "🍄‍🟫"),
            ("root_vegetable", "🫜"),
            ("bread", "🍞"),
            ("croissant", "🥐"),
            ("french_bread", "🥖"),
            ("flatbread", "🫓"),
            ("pretzel", "🥨"),
            ("bagel", "🥯"),
            ("pancakes", "🥞"),
            ("waffle", "🧇"),
            ("cheese", "🧀"),
            ("meat_on_bone", "🍖"),
            ("poultry_leg", "🍗"),
            ("cut_of_meat", "🥩"),
            ("bacon", "🥓"),
            ("hamburger", "🍔"),
            ("french_fries", "🍟"),
            ("pizza", "🍕"),
            ("hotdog", "🌭"),
            ("sandwich", "🥪"),
            ("taco", "🌮"),
            ("burrito", "🌯"),
            ("tamale", "🫔"),
            ("stuffed_flatbread", "🥙"),
            ("falafel", "🧆"),
            ("egg", "🥚"),
            ("cooking", "🍳"),
            ("shallow_pan_of_food", "🥘"),
            ("stew", "🍲"),
            ("fondue", "🫕"),
            ("bowl_with_spoon", "🥣"),
            ("green_salad", "🥗"),
            ("popcorn", "🍿"),
            ("butter", "🧈"),
            ("salt", "🧂"),
            ("canned_food", "🥫"),
            ("bento", "🍱"),
            ("rice_cracker", "🍘"),
            ("rice_ball", "🍙"),
            ("cooked_rice", "🍚"),
            ("curry_rice", "🍛"),
            ("ramen", "🍜"),
            ("spaghetti", "🍝"),
            ("sweet_potato", "🍠"),
            ("oden", "🍢"),
            ("sushi", "🍣"),
            ("fried_shrimp", "🍤"),
            ("fish_cake_with_swirl", "🍥"),
            ("moon_cake", "🥮"),
            ("dango", "🍡"),
            ("dumpling", "🥟"),
            ("fortune_cookie", "🥠"),
            ("takeout_box", "🥡"),
            ("icecream", "🍦"),
            ("shaved_ice", "🍧"),
            ("ice_cream", "🍨"),
            ("doughnut", "🍩"),
            ("cookie", "🍪"),
            ("birthday", "🎂"),
            ("cake", "🍰"),
            ("cupcake", "🧁"),
            ("pie", "🥧"),
            ("chocolate_bar", "🍫"),
            ("candy", "🍬"),
            ("lollipop", "🍭"),
            ("custard", "🍮"),
            ("honey_pot", "🍯"),
            ("baby_bottle", "🍼"),
            ("milk", "🥛"),
            ("coffee", "☕"),
            ("teapot", "🫖"),
            ("teacup_without_handle", "🍵"),
            ("sake", "🍶"),
            ("champagne", "🍾"),
            ("wine_glass", "🍷"),
            ("cocktail", "🍸"),
            ("tropical_drink", "🍹"),
            ("beer", "🍺"),
            ("beers", "🍻"),
            ("clinking_glasses", "🥂"),
            ("tumbler_glass", "🥃"),
            ("pouring_liquid", "🫗"),
            ("cup_with_straw", "🥤"),
            ("bubble_tea", "🧋"),
            ("beverage_box", "🧃"),
            ("mate", "🧉"),
            ("ice_cube", "🧊"),
            ("chopsticks", "🥢"),
            ("fork_and_knife_with_plate", "🍽️"),
            ("fork_and_knife", "🍴"),
            ("spoon", "🥄"),
            ("knife", "🔪"),
            ("jar", "🫙"),
            ("amphora", "🏺"),
        ],
    ),
    (
        "Travel and places",
        &[
            ("earth_africa", "🌍"),
            ("earth_americas", "🌎"),
            ("earth_asia", "🌏"),
            ("globe_with_meridians", "🌐"),
            ("world_map", "🗺️"),
            ("map_of_japan", "🗾"),
            ("compass", "🧭"),
            ("mountain_snow", "🏔️"),
            ("mountain", "⛰️"),
            ("volcano", "🌋"),
            ("mount_fuji", "🗻"),
            ("camping", "🏕️"),
            ("beach_with_umbrella", "🏖️"),
            ("desert", "🏜️"),
            ("island", "🏝️"),
            ("park", "🏞️"),
            ("stadium", "🏟️"),
            ("classical_building", "🏛️"),
            ("construction_site", "🏗️"),
            ("bricks", "🧱"),
            ("rock", "🪨"),
            ("wood", "🪵"),
            ("hut", "🛖"),
            ("homes", "🏘️"),
            ("house_abandoned", "🏚️"),
            ("house", "🏠"),
            ("house_with_garden", "🏡"),
            ("office", "🏢"),
            ("japanese_post_office", "🏣"),
            ("post_office", "🏤"),
            ("hospital", "🏥"),
            ("bank", "🏦"),
            ("hotel", "🏨"),
            ("love_hotel", "🏩"),
            ("convenience_store", "🏪"),
            ("school", "🏫"),
            ("department_store", "🏬"),
            ("factory", "🏭"),
            ("japanese_castle", "🏯"),
            ("european_castle", "🏰"),
            ("wedding", "💒"),
            ("tokyo_tower", "🗼"),
            ("statue_of_liberty", "🗽"),
            ("church", "⛪"),
            ("mosque", "🕌"),
            ("hindu_temple", "🛕"),
            ("synagogue", "🕍"),
            ("shinto_shrine", "⛩️"),
            ("kaaba", "🕋"),
            ("fountain", "⛲"),
            ("tent", "⛺"),
            ("foggy", "🌁"),
            ("night_with_stars", "🌃"),
            ("cityscape", "🏙️"),
            ("sunrise_over_mountains", "🌄"),
            ("sunrise", "🌅"),
            ("city_dusk", "🌆"),
            ("city_sunset", "🌇"),
            ("bridge_at_night", "🌉"),
            ("hotsprings", "♨️"),
            ("carousel_horse", "🎠"),
            ("playground_slide", "🛝"),
            ("ferris_wheel", "🎡"),
            ("roller_coaster", "🎢"),
            ("barber", "💈"),
            ("circus_tent", "🎪"),
            ("steam_locomotive", "🚂"),
            ("railway_car", "🚃"),
            ("high_speed_train", "🚄"),
            ("bullet_train", "🚅"),
            ("train2", "🚆"),
            ("metro", "🚇"),
            ("light_rail", "🚈"),
            ("station", "🚉"),
            ("tram", "🚊"),
            ("monorail", "🚝"),
            ("mountain_railway", "🚞"),
            ("tram_car", "🚋"),
            ("bus", "🚌"),
            ("oncoming_bus", "🚍"),
            ("trolleybus", "🚎"),
            ("minibus", "🚐"),
            ("ambulance", "🚑"),
            ("fire_engine", "🚒"),
            ("police_car", "🚓"),
            ("oncoming_police_car", "🚔"),
            ("taxi", "🚕"),
            ("oncoming_taxi", "🚖"),
            ("red_car", "🚗"),
            ("oncoming_automobile", "🚘"),
            ("blue_car", "🚙"),
            ("pickup_truck", "🛻"),
            ("delivery_truck", "🚚"),
            ("articulated_lorry", "🚛"),
            ("tractor", "🚜"),
            ("race_car", "🏎️"),
            ("motorcycle", "🏍️"),
            ("motor_scooter", "🛵"),
            ("manual_wheelchair", "🦽"),
            ("motorized_wheelchair", "🦼"),
            ("auto_rickshaw", "🛺"),
            ("bicycle", "🚲"),
            ("scooter", "🛴"),
            ("skateboard", "🛹"),
            ("roller_skate", "🛼"),
            ("busstop", "🚏"),
            ("motorway", "🛣️"),
            ("railway_track", "🛤️"),
            ("oil_drum", "🛢️"),
            ("fuel_pump", "⛽"),
            ("wheel", "🛞"),
            ("rotating_light", "🚨"),
            ("traffic_light", "🚥"),
            ("vertical_traffic_light", "🚦"),
            ("octagonal_sign", "🛑"),
            ("construction", "🚧"),
            ("anchor", "⚓"),
            ("ring_buoy", "🛟"),
            ("sailboat", "⛵"),
            ("canoe", "🛶"),
            ("speedboat", "🚤"),
            ("cruise_ship", "🛳️"),
            ("ferry", "⛴️"),
            ("motorboat", "🛥️"),
            ("ship", "🚢"),
            ("airplane", "✈️"),
            ("airplane_small", "🛩️"),
            ("airplane_departure", "🛫"),
            ("airplane_arriving", "🛬"),
            ("parachute", "🪂"),
            ("seat", "💺"),
            ("helicopter", "🚁"),
            ("suspension_railway", "🚟"),
            ("mountain_cableway", "🚠"),
            ("aerial_tramway", "🚡"),
            ("satellite_orbital", "🛰️"),
            ("rocket", "🚀"),
            ("flying_saucer", "🛸"),
            ("bellhop", "🛎️"),
            ("luggage", "🧳"),
            ("hourglass_done", "⌛"),
            ("hourglass_not_done", "⏳"),
            ("watch", "⌚"),
            ("alarm_clock", "⏰"),
            ("stopwatch", "⏱️"),
            ("timer", "⏲️"),
            ("clock", "🕰️"),
            ("clock12", "🕛"),
            ("twelve_thirty", "🕧"),
            ("one_oclock", "🕐"),
            ("clock130", "🕜"),
            ("clock2", "🕑"),
            ("clock230", "🕝"),
            ("clock3", "🕒"),
            ("clock330", "🕞"),
            ("clock4", "🕓"),
            ("four_thirty", "🕟"),
            ("five_oclock", "🕔"),
            ("clock530", "🕠"),
            ("clock6", "🕕"),
            ("clock630", "🕡"),
            ("clock7", "🕖"),
            ("clock730", "🕢"),
            ("clock8", "🕗"),
            ("eight_thirty", "🕣"),
            ("nine_oclock", "🕘"),
            ("clock930", "🕤"),
            ("clock10", "🕙"),
            ("clock1030", "🕥"),
            ("clock11", "🕚"),
            ("clock1130", "🕦"),
            ("new_moon", "🌑"),
            ("waxing_crescent_moon", "🌒"),
            ("first_quarter_moon", "🌓"),
            ("waxing_gibbous_moon", "🌔"),
            ("full_moon", "🌕"),
            ("waning_gibbous_moon", "🌖"),
            ("last_quarter_moon", "🌗"),
            ("waning_crescent_moon", "🌘"),
            ("crescent_moon", "🌙"),
            ("new_moon_face", "🌚"),
            ("first_quarter_moon_face", "🌛"),
            ("last_quarter_moon_with_face", "🌜"),
            ("thermometer", "🌡️"),
            ("sunny", "☀️"),
            ("full_moon_with_face", "🌝"),
            ("sun_with_face", "🌞"),
            ("ringed_planet", "🪐"),
            ("star", "⭐"),
            ("glowing_star", "🌟"),
            ("stars", "🌠"),
            ("milky_way", "🌌"),
            ("cloud", "☁️"),
            ("partly_sunny", "⛅"),
            ("thunder_cloud_rain", "⛈️"),
            ("white_sun_small_cloud", "🌤️"),
            ("sun_behind_large_cloud", "🌥️"),
            ("sun_behind_rain_cloud", "🌦️"),
            ("cloud_rain", "🌧️"),
            ("cloud_snow", "🌨️"),
            ("cloud_lightning", "🌩️"),
            ("cloud_tornado", "🌪️"),
            ("fog", "🌫️"),
            ("wind_blowing_face", "🌬️"),
            ("cyclone", "🌀"),
            ("rainbow", "🌈"),
            ("closed_umbrella", "🌂"),
            ("umbrella2", "☂️"),
            ("umbrella", "☔"),
            ("beach_umbrella", "⛱️"),
            ("zap", "⚡"),
            ("snowflake", "❄️"),
            ("snowman", "☃️"),
            ("snowman_without_snow", "⛄"),
            ("comet", "☄️"),
            ("fire", "🔥"),
            ("droplet", "💧"),
            ("ocean", "🌊"),
        ],
    ),
    (
        "Activities",
        &[
            ("jack_o_lantern", "🎃"),
            ("christmas_tree", "🎄"),
            ("fireworks", "🎆"),
            ("sparkler", "🎇"),
            ("firecracker", "🧨"),
            ("sparkles", "✨"),
            ("balloon", "🎈"),
            ("tada", "🎉"),
            ("confetti_ball", "🎊"),
            ("tanabata_tree", "🎋"),
            ("pine_decoration", "🎍"),
            ("dolls", "🎎"),
            ("flags", "🎏"),
            ("wind_chime", "🎐"),
            ("rice_scene", "🎑"),
            ("red_envelope", "🧧"),
            ("ribbon", "🎀"),
            ("wrapped_gift", "🎁"),
            ("reminder_ribbon", "🎗️"),
            ("tickets", "🎟️"),
            ("ticket", "🎫"),
            ("military_medal", "🎖️"),
            ("trophy", "🏆"),
            ("medal", "🏅"),
            ("first_place", "🥇"),
            ("2nd_place_medal", "🥈"),
            ("3rd_place_medal", "🥉"),
            ("soccer", "⚽"),
            ("baseball", "⚾"),
            ("softball", "🥎"),
            ("basketball", "🏀"),
            ("volleyball", "🏐"),
            ("football", "🏈"),
            ("rugby_football", "🏉"),
            ("tennis", "🎾"),
            ("flying_disc", "🥏"),
            ("bowling", "🎳"),
            ("cricket_game", "🏏"),
            ("field_hockey", "🏑"),
            ("hockey", "🏒"),
            ("lacrosse", "🥍"),
            ("ping_pong", "🏓"),
            ("badminton", "🏸"),
            ("boxing_glove", "🥊"),
            ("martial_arts_uniform", "🥋"),
            ("goal", "🥅"),
            ("golf", "⛳"),
            ("ice_skate", "⛸️"),
            ("fishing_pole_and_fish", "🎣"),
            ("diving_mask", "🤿"),
            ("running_shirt", "🎽"),
            ("ski", "🎿"),
            ("sled", "🛷"),
            ("curling_stone", "🥌"),
            ("dart", "🎯"),
            ("yo_yo", "🪀"),
            ("kite", "🪁"),
            ("water_pistol", "🔫"),
            ("pool_8_ball", "🎱"),
            ("crystal_ball", "🔮"),
            ("magic_wand", "🪄"),
            ("video_game", "🎮"),
            ("joystick", "🕹️"),
            ("slot_machine", "🎰"),
            ("game_die", "🎲"),
            ("puzzle_piece", "🧩"),
            ("teddy_bear", "🧸"),
            ("piñata", "🪅"),
            ("mirror_ball", "🪩"),
            ("nesting_dolls", "🪆"),
            ("spades", "♠️"),
            ("hearts", "♥️"),
            ("diamonds", "♦️"),
            ("club_suit", "♣️"),
            ("chess_pawn", "♟️"),
            ("black_joker", "🃏"),
            ("mahjong", "🀄"),
            ("flower_playing_cards", "🎴"),
            ("performing_arts", "🎭"),
            ("frame_photo", "🖼️"),
            ("art", "🎨"),
            ("thread", "🧵"),
            ("sewing_needle", "🪡"),
            ("yarn", "🧶"),
            ("knot", "🪢"),
        ],
    ),
    (
        "Objects",
        &[
            ("eyeglasses", "👓"),
            ("dark_sunglasses", "🕶️"),
            ("goggles", "🥽"),
            ("lab_coat", "🥼"),
            ("safety_vest", "🦺"),
            ("necktie", "👔"),
            ("shirt", "👕"),
            ("jeans", "👖"),
            ("scarf", "🧣"),
            ("gloves", "🧤"),
            ("coat", "🧥"),
            ("socks", "🧦"),
            ("dress", "👗"),
            ("kimono", "👘"),
            ("sari", "🥻"),
            ("one_piece_swimsuit", "🩱"),
            ("briefs", "🩲"),
            ("shorts", "🩳"),
            ("bikini", "👙"),
            ("womans_clothes", "👚"),
            ("folding_hand_fan", "🪭"),
            ("purse", "👛"),
            ("handbag", "👜"),
            ("pouch", "👝"),
            ("shopping_bags", "🛍️"),
            ("school_satchel", "🎒"),
            ("thong_sandal", "🩴"),
            ("mans_shoe", "👞"),
            ("athletic_shoe", "👟"),
            ("hiking_boot", "🥾"),
            ("womans_flat_shoe", "🥿"),
            ("high_heel", "👠"),
            ("sandal", "👡"),
            ("ballet_shoes", "🩰"),
            ("womans_boot", "👢"),
            ("hair_pick", "🪮"),
            ("crown", "👑"),
            ("womans_hat", "👒"),
            ("tophat", "🎩"),
            ("mortar_board", "🎓"),
            ("billed_cap", "🧢"),
            ("military_helmet", "🪖"),
            ("rescue_workers_helmet", "⛑️"),
            ("prayer_beads", "📿"),
            ("lipstick", "💄"),
            ("ring", "💍"),
            ("gem", "💎"),
            ("mute", "🔇"),
            ("speaker", "🔈"),
            ("sound", "🔉"),
            ("speaker_high_volume", "🔊"),
            ("loudspeaker", "📢"),
            ("mega", "📣"),
            ("postal_horn", "📯"),
            ("bell", "🔔"),
            ("no_bell", "🔕"),
            ("musical_score", "🎼"),
            ("musical_note", "🎵"),
            ("musical_notes", "🎶"),
            ("studio_microphone", "🎙️"),
            ("level_slider", "🎚️"),
            ("control_knobs", "🎛️"),
            ("microphone", "🎤"),
            ("headphones", "🎧"),
            ("radio", "📻"),
            ("saxophone", "🎷"),
            ("accordion", "🪗"),
            ("guitar", "🎸"),
            ("musical_keyboard", "🎹"),
            ("trumpet", "🎺"),
            ("violin", "🎻"),
            ("banjo", "🪕"),
            ("drum", "🥁"),
            ("long_drum", "🪘"),
            ("maracas", "🪇"),
            ("flute", "🪈"),
            ("harp", "🪉"),
            ("mobile_phone", "📱"),
            ("calling", "📲"),
            ("telephone", "☎️"),
            ("telephone_receiver", "📞"),
            ("pager", "📟"),
            ("fax", "📠"),
            ("battery", "🔋"),
            ("low_battery", "🪫"),
            ("electric_plug", "🔌"),
            ("computer", "💻"),
            ("desktop", "🖥️"),
            ("printer", "🖨️"),
            ("keyboard", "⌨️"),
            ("mouse_three_button", "🖱️"),
            ("trackball", "🖲️"),
            ("computer_disk", "💽"),
            ("floppy_disk", "💾"),
            ("optical_disk", "💿"),
            ("dvd", "📀"),
            ("abacus", "🧮"),
            ("movie_camera", "🎥"),
            ("film_frames", "🎞️"),
            ("film_projector", "📽️"),
            ("clapper_board", "🎬"),
            ("television", "📺"),
            ("camera", "📷"),
            ("camera_with_flash", "📸"),
            ("video_camera", "📹"),
            ("vhs", "📼"),
            ("mag", "🔍"),
            ("magnifying_glass_tilted_right", "🔎"),
            ("candle", "🕯️"),
            ("bulb", "💡"),
            ("flashlight", "🔦"),
            ("izakaya_lantern", "🏮"),
            ("diya_lamp", "🪔"),
            ("notebook_with_decorative_cover", "📔"),
            ("closed_book", "📕"),
            ("open_book", "📖"),
            ("green_book", "📗"),
            ("blue_book", "📘"),
            ("orange_book", "📙"),
            ("books", "📚"),
            ("notebook", "📓"),
            ("ledger", "📒"),
            ("page_with_curl", "📃"),
            ("scroll", "📜"),
            ("page_facing_up", "📄"),
            ("newspaper", "📰"),
            ("newspaper2", "🗞️"),
            ("bookmark_tabs", "📑"),
            ("bookmark", "🔖"),
            ("label", "🏷️"),
            ("money_bag", "💰"),
            ("coin", "🪙"),
            ("yen_banknote", "💴"),
            ("dollar", "💵"),
            ("euro", "💶"),
            ("pound", "💷"),
            ("money_with_wings", "💸"),
            ("credit_card", "💳"),
            ("receipt", "🧾"),
            ("chart_increasing_with_yen", "💹"),
            ("envelope", "✉️"),
            ("e_mail", "📧"),
            ("incoming_envelope", "📨"),
            ("envelope_with_arrow", "📩"),
            ("outbox_tray", "📤"),
            ("inbox_tray", "📥"),
            ("package", "📦"),
            ("closed_mailbox_with_raised_flag", "📫"),
            ("closed_mailbox_with_lowered_flag", "📪"),
            ("mailbox_with_mail", "📬"),
            ("mailbox_with_no_mail", "📭"),
            ("postbox", "📮"),
            ("ballot_box", "🗳️"),
            ("pencil2", "✏️"),
            ("black_nib", "✒️"),
            ("fountain_pen", "🖋️"),
            ("pen", "🖊️"),
            ("paintbrush", "🖌️"),
            ("crayon", "🖍️"),
            ("pencil", "📝"),
            ("briefcase", "💼"),
            ("file_folder", "📁"),
            ("open_file_folder", "📂"),
            ("card_index_dividers", "🗂️"),
            ("calendar", "📅"),
            ("tear_off_calendar", "📆"),
            ("notepad_spiral", "🗒️"),
            ("calendar_spiral", "🗓️"),
            ("card_index", "📇"),
            ("chart_with_upwards_trend", "📈"),
            ("chart_with_downwards_trend", "📉"),
            ("bar_chart", "📊"),
            ("clipboard", "📋"),
            ("pushpin", "📌"),
            ("round_pushpin", "📍"),
            ("paperclip", "📎"),
            ("paperclips", "🖇️"),
            ("straight_ruler", "📏"),
            ("triangular_ruler", "📐"),
            ("scissors", "✂️"),
            ("card_file_box", "🗃️"),
            ("file_cabinet", "🗄️"),
            ("wastebasket", "🗑️"),
            ("lock", "🔒"),
            ("unlock", "🔓"),
            ("lock_with_ink_pen", "🔏"),
            ("closed_lock_with_key", "🔐"),
            ("key", "🔑"),
            ("old_key", "🗝️"),
            ("hammer", "🔨"),
            ("axe", "🪓"),
            ("pick", "⛏️"),
            ("hammer_pick", "⚒️"),
            ("tools", "🛠️"),
            ("dagger", "🗡️"),
            ("crossed_swords", "⚔️"),
            ("bomb", "💣"),
            ("boomerang", "🪃"),
            ("bow_and_arrow", "🏹"),
            ("shield", "🛡️"),
            ("carpentry_saw", "🪚"),
            ("wrench", "🔧"),
            ("screwdriver", "🪛"),
            ("nut_and_bolt", "🔩"),
            ("gear", "⚙️"),
            ("compression", "🗜️"),
            ("scales", "⚖️"),
            ("probing_cane", "🦯"),
            ("link", "🔗"),
            ("broken_chain", "⛓️‍💥"),
            ("chains", "⛓️"),
            ("hook", "🪝"),
            ("toolbox", "🧰"),
            ("magnet", "🧲"),
            ("ladder", "🪜"),
            ("shovel", "🪏"),
            ("alembic", "⚗️"),
            ("test_tube", "🧪"),
            ("petri_dish", "🧫"),
            ("dna", "🧬"),
            ("microscope", "🔬"),
            ("telescope", "🔭"),
            ("satellite_antenna", "📡"),
            ("syringe", "💉"),
            ("drop_of_blood", "🩸"),
            ("pill", "💊"),
            ("adhesive_bandage", "🩹"),
            ("crutch", "🩼"),
            ("stethoscope", "🩺"),
            ("x_ray", "🩻"),
            ("door", "🚪"),
            ("elevator", "🛗"),
            ("mirror", "🪞"),
            ("window", "🪟"),
            ("bed", "🛏️"),
            ("couch", "🛋️"),
            ("chair", "🪑"),
            ("toilet", "🚽"),
            ("plunger", "🪠"),
            ("shower", "🚿"),
            ("bathtub", "🛁"),
            ("mouse_trap", "🪤"),
            ("razor", "🪒"),
            ("squeeze_bottle", "🧴"),
            ("safety_pin", "🧷"),
            ("broom", "🧹"),
            ("basket", "🧺"),
            ("roll_of_paper", "🧻"),
            ("bucket", "🪣"),
            ("soap", "🧼"),
            ("bubbles", "🫧"),
            ("toothbrush", "🪥"),
            ("sponge", "🧽"),
            ("fire_extinguisher", "🧯"),
            ("shopping_cart", "🛒"),
            ("smoking", "🚬"),
            ("coffin", "⚰️"),
            ("headstone", "🪦"),
            ("urn", "⚱️"),
            ("nazar_amulet", "🧿"),
            ("hamsa", "🪬"),
            ("moai", "🗿"),
            ("placard", "🪧"),
            ("identification_card", "🪪"),
        ],
    ),
    (
        "Symbols",
        &[
            ("atm", "🏧"),
            ("put_litter_in_its_place", "🚮"),
            ("potable_water", "🚰"),
            ("wheelchair", "♿"),
            ("mens", "🚹"),
            ("womens_room", "🚺"),
            ("restroom", "🚻"),
            ("baby_symbol", "🚼"),
            ("water_closet", "🚾"),
            ("passport_control", "🛂"),
            ("customs", "🛃"),
            ("baggage_claim", "🛄"),
            ("left_luggage", "🛅"),
            ("warning", "⚠️"),
            ("children_crossing", "🚸"),
            ("no_entry", "⛔"),
            ("no_entry_sign", "🚫"),
            ("no_bicycles", "🚳"),
            ("no_smoking", "🚭"),
            ("do_not_litter", "🚯"),
            ("non_potable_water", "🚱"),
            ("no_pedestrians", "🚷"),
            ("no_mobile_phones", "📵"),
            ("underage", "🔞"),
            ("radioactive", "☢️"),
            ("biohazard", "☣️"),
            ("arrow_up", "⬆️"),
            ("arrow_upper_right", "↗️"),
            ("arrow_right", "➡️"),
            ("down_right_arrow", "↘️"),
            ("down_arrow", "⬇️"),
            ("arrow_lower_left", "↙️"),
            ("arrow_left", "⬅️"),
            ("arrow_upper_left", "↖️"),
            ("arrow_up_down", "↕️"),
            ("left_right_arrow", "↔️"),
            ("leftwards_arrow_with_hook", "↩️"),
            ("left_arrow_curving_right", "↪️"),
            ("right_arrow_curving_up", "⤴️"),
            ("arrow_heading_down", "⤵️"),
            ("arrows_clockwise", "🔃"),
            ("arrows_counterclockwise", "🔄"),
            ("back", "🔙"),
            ("end", "🔚"),
            ("on_arrow", "🔛"),
            ("soon_arrow", "🔜"),
            ("top_arrow", "🔝"),
            ("place_of_worship", "🛐"),
            ("atom", "⚛️"),
            ("om_symbol", "🕉️"),
            ("star_of_david", "✡️"),
            ("wheel_of_dharma", "☸️"),
            ("yin_yang", "☯️"),
            ("latin_cross", "✝️"),
            ("orthodox_cross", "☦️"),
            ("star_and_crescent", "☪️"),
            ("peace", "☮️"),
            ("menorah", "🕎"),
            ("six_pointed_star", "🔯"),
            ("khanda", "🪯"),
            ("aries", "♈"),
            ("taurus", "♉"),
            ("gemini", "♊"),
            ("cancer", "♋"),
            ("leo", "♌"),
            ("virgo", "♍"),
            ("libra", "♎"),
            ("scorpius", "♏"),
            ("sagittarius", "♐"),
            ("capricorn", "♑"),
            ("aquarius", "♒"),
            ("pisces", "♓"),
            ("ophiuchus", "⛎"),
            ("twisted_rightwards_arrows", "🔀"),
            ("repeat", "🔁"),
            ("repeat_one", "🔂"),
            ("arrow_forward", "▶️"),
            ("fast_forward_button", "⏩"),
            ("next_track_button", "⏭️"),
            ("play_pause", "⏯️"),
            ("arrow_backward", "◀️"),
            ("rewind", "⏪"),
            ("track_previous", "⏮️"),
            ("arrow_up_small", "🔼"),
            ("arrow_double_up", "⏫"),
            ("downwards_button", "🔽"),
            ("fast_down_button", "⏬"),
            ("pause_button", "⏸️"),
            ("stop_button", "⏹️"),
            ("record_button", "⏺️"),
            ("eject", "⏏️"),
            ("cinema", "🎦"),
            ("low_brightness", "🔅"),
            ("bright_button", "🔆"),
            ("antenna_bars", "📶"),
            ("wireless", "🛜"),
            ("vibration_mode", "📳"),
            ("mobile_phone_off", "📴"),
            ("female_sign", "♀️"),
            ("male_sign", "♂️"),
            ("transgender_symbol", "⚧️"),
            ("multiply", "✖️"),
            ("plus", "➕"),
            ("heavy_minus_sign", "➖"),
            ("heavy_division_sign", "➗"),
            ("heavy_equals_sign", "🟰"),
            ("infinity", "♾️"),
            ("bangbang", "‼️"),
            ("interrobang", "⁉️"),
            ("red_question_mark", "❓"),
            ("white_question_mark", "❔"),
            ("grey_exclamation", "❕"),
            ("exclamation", "❗"),
            ("wavy_dash", "〰️"),
            ("currency_exchange", "💱"),
            ("heavy_dollar_sign", "💲"),
            ("medical_symbol", "⚕️"),
            ("recycling_symbol", "♻️"),
            ("fleur_de_lis", "⚜️"),
            ("trident", "🔱"),
            ("name_badge", "📛"),
            ("beginner", "🔰"),
            ("o", "⭕"),
            ("white_check_mark", "✅"),
            ("ballot_box_with_check", "☑️"),
            ("check_mark", "✔️"),
            ("cross_mark", "❌"),
            ("negative_squared_cross_mark", "❎"),
            ("curly_loop", "➰"),
            ("loop", "➿"),
            ("part_alternation_mark", "〽️"),
            ("eight_spoked_asterisk", "✳️"),
            ("eight_pointed_black_star", "✴️"),
            ("sparkle", "❇️"),
            ("copyright", "©️"),
            ("registered", "®️"),
            ("trade_mark", "™️"),
            ("splatter", "🫟"),
            ("hash", "#️⃣"),
            ("asterisk", "*️⃣"),
            ("zero", "0️⃣"),
            ("one", "1️⃣"),
            ("keycap_2", "2️⃣"),
            ("keycap_3", "3️⃣"),
            ("four", "4️⃣"),
            ("five", "5️⃣"),
            ("six", "6️⃣"),
            ("seven", "7️⃣"),
            ("eight", "8️⃣"),
            ("nine", "9️⃣"),
            ("keycap_10", "🔟"),
            ("input_latin_uppercase", "🔠"),
            ("abcd", "🔡"),
            ("1234", "🔢"),
            ("symbols", "🔣"),
            ("abc", "🔤"),
            ("a", "🅰️"),
            ("ab", "🆎"),
            ("b_button_blood_type", "🅱️"),
            ("cl_button", "🆑"),
            ("cool", "🆒"),
            ("free", "🆓"),
            ("information_source", "ℹ️"),
            ("id", "🆔"),
            ("circled_m", "Ⓜ️"),
            ("new", "🆕"),
            ("ng_button", "🆖"),
            ("o_button_blood_type", "🅾️"),
            ("ok", "🆗"),
            ("parking", "🅿️"),
            ("sos", "🆘"),
            ("up", "🆙"),
            ("vs", "🆚"),
            ("koko", "🈁"),
            ("japanese_service_charge_button", "🈂️"),
            ("japanese_monthly_amount_button", "🈷️"),
            ("u6709", "🈶"),
            ("u6307", "🈯"),
            ("ideograph_advantage", "🉐"),
            ("u5272", "🈹"),
            ("u7121", "🈚"),
            ("u7981", "🈲"),
            ("japanese_acceptable_button", "🉑"),
            ("japanese_application_button", "🈸"),
            ("u5408", "🈴"),
            ("u7a7a", "🈳"),
            ("congratulations", "㊗️"),
            ("secret", "㊙️"),
            ("u55b6", "🈺"),
            ("u6e80", "🈵"),
            ("red_circle", "🔴"),
            ("orange_circle", "🟠"),
            ("yellow_circle", "🟡"),
            ("green_circle", "🟢"),
            ("blue_circle", "🔵"),
            ("purple_circle", "🟣"),
            ("brown_circle", "🟤"),
            ("black_circle", "⚫"),
            ("white_circle", "⚪"),
            ("red_square", "🟥"),
            ("orange_square", "🟧"),
            ("yellow_square", "🟨"),
            ("green_square", "🟩"),
            ("blue_square", "🟦"),
            ("purple_square", "🟪"),
            ("brown_square", "🟫"),
            ("black_large_square", "⬛"),
            ("white_large_square", "⬜"),
            ("black_medium_square", "◼️"),
            ("white_medium_square", "◻️"),
            ("black_medium_small_square", "◾"),
            ("white_medium_small_square", "◽"),
            ("black_small_square", "▪️"),
            ("white_small_square", "▫️"),
            ("large_orange_diamond", "🔶"),
            ("large_blue_diamond", "🔷"),
            ("small_orange_diamond", "🔸"),
            ("small_blue_diamond", "🔹"),
            ("small_red_triangle", "🔺"),
            ("small_red_triangle_down", "🔻"),
            ("diamond_shape_with_a_dot_inside", "💠"),
            ("radio_button", "🔘"),
            ("white_square_button", "🔳"),
            ("black_square_button", "🔲"),
        ],
    ),
    (
        "Flags",
        &[
            ("checkered_flag", "🏁"),
            ("triangular_flag_on_post", "🚩"),
            ("crossed_flags", "🎌"),
            ("flag_black", "🏴"),
            ("flag_white", "🏳️"),
            ("rainbow_flag", "🏳️‍🌈"),
            ("transgender_flag", "🏳️‍⚧️"),
            ("pirate_flag", "🏴‍☠️"),
            ("flag_ac", "🇦🇨"),
            ("flag_ad", "🇦🇩"),
            ("flag_ae", "🇦🇪"),
            ("flag_af", "🇦🇫"),
            ("flag_ag", "🇦🇬"),
            ("flag_ai", "🇦🇮"),
            ("flag_albania", "🇦🇱"),
            ("flag_armenia", "🇦🇲"),
            ("flag_ao", "🇦🇴"),
            ("flag_aq", "🇦🇶"),
            ("flag_ar", "🇦🇷"),
            ("flag_as", "🇦🇸"),
            ("flag_at", "🇦🇹"),
            ("flag_au", "🇦🇺"),
            ("flag_aruba", "🇦🇼"),
            ("flag_land_islands", "🇦🇽"),
            ("flag_az", "🇦🇿"),
            ("flag_ba", "🇧🇦"),
            ("flag_bb", "🇧🇧"),
            ("flag_bd", "🇧🇩"),
            ("flag_be", "🇧🇪"),
            ("flag_bf", "🇧🇫"),
            ("flag_bulgaria", "🇧🇬"),
            ("flag_bahrain", "🇧🇭"),
            ("flag_bi", "🇧🇮"),
            ("flag_bj", "🇧🇯"),
            ("flag_bl", "🇧🇱"),
            ("flag_bm", "🇧🇲"),
            ("flag_bn", "🇧🇳"),
            ("flag_bo", "🇧🇴"),
            ("flag_caribbean_netherlands", "🇧🇶"),
            ("flag_brazil", "🇧🇷"),
            ("flag_bs", "🇧🇸"),
            ("flag_bt", "🇧🇹"),
            ("flag_bv", "🇧🇻"),
            ("flag_bw", "🇧🇼"),
            ("flag_by", "🇧🇾"),
            ("flag_bz", "🇧🇿"),
            ("flag_canada", "🇨🇦"),
            ("flag_cocos_keeling_islands", "🇨🇨"),
            ("flag_cd", "🇨🇩"),
            ("flag_cf", "🇨🇫"),
            ("flag_cg", "🇨🇬"),
            ("flag_ch", "🇨🇭"),
            ("flag_ci", "🇨🇮"),
            ("flag_ck", "🇨🇰"),
            ("flag_chile", "🇨🇱"),
            ("flag_cameroon", "🇨🇲"),
            ("flag_cn", "🇨🇳"),
            ("flag_co", "🇨🇴"),
            ("flag_cp", "🇨🇵"),
            ("flag_sark", "🇨🇶"),
            ("flag_cr", "🇨🇷"),
            ("flag_cu", "🇨🇺"),
            ("flag_cv", "🇨🇻"),
            ("flag_cura_ao", "🇨🇼"),
            ("flag_christmas_island", "🇨🇽"),
            ("flag_cy", "🇨🇾"),
            ("flag_cz", "🇨🇿"),
            ("flag_de", "🇩🇪"),
            ("flag_dg", "🇩🇬"),
            ("flag_dj", "🇩🇯"),
            ("flag_dk", "🇩🇰"),
            ("flag_dominica", "🇩🇲"),
            ("flag_dominican_republic", "🇩🇴"),
            ("flag_dz", "🇩🇿"),
            ("flag_ea", "🇪🇦"),
            ("flag_ec", "🇪🇨"),
            ("flag_ee", "🇪🇪"),
            ("flag_eg", "🇪🇬"),
            ("flag_eh", "🇪🇭"),
            ("flag_eritrea", "🇪🇷"),
            ("flag_spain", "🇪🇸"),
            ("flag_et", "🇪🇹"),
            ("flag_eu", "🇪🇺"),
            ("flag_fi", "🇫🇮"),
            ("flag_fj", "🇫🇯"),
            ("flag_fk", "🇫🇰"),
            ("flag_fm", "🇫🇲"),
            ("flag_faroe_islands", "🇫🇴"),
            ("flag_france", "🇫🇷"),
            ("flag_ga", "🇬🇦"),
            ("flag_gb", "🇬🇧"),
            ("flag_gd", "🇬🇩"),
            ("flag_ge", "🇬🇪"),
            ("flag_gf", "🇬🇫"),
            ("flag_gg", "🇬🇬"),
            ("flag_ghana", "🇬🇭"),
            ("flag_gibraltar", "🇬🇮"),
            ("flag_gl", "🇬🇱"),
            ("flag_gm", "🇬🇲"),
            ("flag_gn", "🇬🇳"),
            ("flag_gp", "🇬🇵"),
            ("flag_gq", "🇬🇶"),
            ("flag_gr", "🇬🇷"),
            ("flag_south_georgia_south_sandwich_islands", "🇬🇸"),
            ("flag_guatemala", "🇬🇹"),
            ("flag_gu", "🇬🇺"),
            ("flag_gw", "🇬🇼"),
            ("flag_gy", "🇬🇾"),
            ("flag_hk", "🇭🇰"),
            ("flag_hm", "🇭🇲"),
            ("flag_hn", "🇭🇳"),
            ("flag_croatia", "🇭🇷"),
            ("flag_haiti", "🇭🇹"),
            ("flag_hu", "🇭🇺"),
            ("flag_ic", "🇮🇨"),
            ("flag_id", "🇮🇩"),
            ("flag_ie", "🇮🇪"),
            ("flag_il", "🇮🇱"),
            ("flag_im", "🇮🇲"),
            ("flag_india", "🇮🇳"),
            ("flag_british_indian_ocean_territory", "🇮🇴"),
            ("flag_iq", "🇮🇶"),
            ("flag_ir", "🇮🇷"),
            ("flag_is", "🇮🇸"),
            ("flag_it", "🇮🇹"),
            ("flag_je", "🇯🇪"),
            ("flag_jm", "🇯🇲"),
            ("flag_jordan", "🇯🇴"),
            ("flag_japan", "🇯🇵"),
            ("flag_ke", "🇰🇪"),
            ("flag_kg", "🇰🇬"),
            ("flag_kh", "🇰🇭"),
            ("flag_ki", "🇰🇮"),
            ("flag_km", "🇰🇲"),
            ("flag_kn", "🇰🇳"),
            ("flag_north_korea", "🇰🇵"),
            ("flag_south_korea", "🇰🇷"),
            ("flag_kw", "🇰🇼"),
            ("flag_ky", "🇰🇾"),
            ("flag_kz", "🇰🇿"),
            ("flag_la", "🇱🇦"),
            ("flag_lb", "🇱🇧"),
            ("flag_lc", "🇱🇨"),
            ("flag_liechtenstein", "🇱🇮"),
            ("flag_sri_lanka", "🇱🇰"),
            ("flag_lr", "🇱🇷"),
            ("flag_ls", "🇱🇸"),
            ("flag_lt", "🇱🇹"),
            ("flag_lu", "🇱🇺"),
            ("flag_lv", "🇱🇻"),
            ("flag_ly", "🇱🇾"),
            ("flag_morocco", "🇲🇦"),
            ("flag_monaco", "🇲🇨"),
            ("flag_md", "🇲🇩"),
            ("flag_me", "🇲🇪"),
            ("flag_mf", "🇲🇫"),
            ("flag_mg", "🇲🇬"),
            ("flag_mh", "🇲🇭"),
            ("flag_mk", "🇲🇰"),
            ("flag_mali", "🇲🇱"),
            ("flag_myanmar_burma", "🇲🇲"),
            ("flag_mn", "🇲🇳"),
            ("flag_mo", "🇲🇴"),
            ("flag_mp", "🇲🇵"),
            ("flag_mq", "🇲🇶"),
            ("flag_mr", "🇲🇷"),
            ("flag_ms", "🇲🇸"),
            ("flag_malta", "🇲🇹"),
            ("flag_mauritius", "🇲🇺"),
            ("flag_mv", "🇲🇻"),
            ("flag_mw", "🇲🇼"),
            ("flag_mx", "🇲🇽"),
            ("flag_my", "🇲🇾"),
            ("flag_mz", "🇲🇿"),
            ("flag_na", "🇳🇦"),
            ("flag_new_caledonia", "🇳🇨"),
            ("flag_niger", "🇳🇪"),
            ("flag_nf", "🇳🇫"),
            ("flag_ng", "🇳🇬"),
            ("flag_ni", "🇳🇮"),
            ("flag_nl", "🇳🇱"),
            ("flag_no", "🇳🇴"),
            ("flag_np", "🇳🇵"),
            ("flag_nauru", "🇳🇷"),
            ("flag_niue", "🇳🇺"),
            ("flag_nz", "🇳🇿"),
            ("flag_om", "🇴🇲"),
            ("flag_pa", "🇵🇦"),
            ("flag_pe", "🇵🇪"),
            ("flag_pf", "🇵🇫"),
            ("flag_pg", "🇵🇬"),
            ("flag_philippines", "🇵🇭"),
            ("flag_pakistan", "🇵🇰"),
            ("flag_pl", "🇵🇱"),
            ("flag_pm", "🇵🇲"),
            ("flag_pn", "🇵🇳"),
            ("flag_pr", "🇵🇷"),
            ("flag_ps", "🇵🇸"),
            ("flag_pt", "🇵🇹"),
            ("flag_palau", "🇵🇼"),
            ("flag_paraguay", "🇵🇾"),
            ("flag_qa", "🇶🇦"),
            ("flag_re", "🇷🇪"),
            ("flag_ro", "🇷🇴"),
            ("flag_rs", "🇷🇸"),
            ("flag_ru", "🇷🇺"),
            ("flag_rw", "🇷🇼"),
            ("flag_saudi_arabia", "🇸🇦"),
            ("flag_solomon_islands", "🇸🇧"),
            ("flag_sc", "🇸🇨"),
            ("flag_sd", "🇸🇩"),
            ("flag_se", "🇸🇪"),
            ("flag_sg", "🇸🇬"),
            ("flag_sh", "🇸🇭"),
            ("flag_si", "🇸🇮"),
            ("flag_svalbard_jan_mayen", "🇸🇯"),
            ("flag_slovakia", "🇸🇰"),
            ("flag_sl", "🇸🇱"),
            ("flag_sm", "🇸🇲"),
            ("flag_sn", "🇸🇳"),
            ("flag_so", "🇸🇴"),
            ("flag_sr", "🇸🇷"),
            ("flag_ss", "🇸🇸"),
            ("flag_s_o_tom_pr_ncipe", "🇸🇹"),
            ("flag_el_salvador", "🇸🇻"),
            ("flag_sx", "🇸🇽"),
            ("flag_sy", "🇸🇾"),
            ("flag_sz", "🇸🇿"),
            ("flag_ta", "🇹🇦"),
            ("flag_tc", "🇹🇨"),
            ("flag_td", "🇹🇩"),
            ("flag_french_southern_territories", "🇹🇫"),
            ("flag_togo", "🇹🇬"),
            ("flag_th", "🇹🇭"),
            ("flag_tj", "🇹🇯"),
            ("flag_tk", "🇹🇰"),
            ("flag_tl", "🇹🇱"),
            ("flag_tm", "🇹🇲"),
            ("flag_tn", "🇹🇳"),
            ("flag_tonga", "🇹🇴"),
            ("flag_t_rkiye", "🇹🇷"),
            ("flag_tt", "🇹🇹"),
            ("flag_tv", "🇹🇻"),
            ("flag_tw", "🇹🇼"),
            ("flag_tz", "🇹🇿"),
            ("flag_ua", "🇺🇦"),
            ("flag_ug", "🇺🇬"),
            ("flag_u_s_outlying_islands", "🇺🇲"),
            ("flag_united_nations", "🇺🇳"),
            ("flag_us", "🇺🇸"),
            ("flag_uy", "🇺🇾"),
            ("flag_uz", "🇺🇿"),
            ("flag_va", "🇻🇦"),
            ("flag_vc", "🇻🇨"),
            ("flag_ve", "🇻🇪"),
            ("flag_british_virgin_islands", "🇻🇬"),
            ("flag_u_s_virgin_islands", "🇻🇮"),
            ("flag_vn", "🇻🇳"),
            ("flag_vu", "🇻🇺"),
            ("flag_wf", "🇼🇫"),
            ("flag_ws", "🇼🇸"),
            ("flag_xk", "🇽🇰"),
            ("flag_ye", "🇾🇪"),
            ("flag_mayotte", "🇾🇹"),
            ("flag_south_africa", "🇿🇦"),
            ("flag_zm", "🇿🇲"),
            ("flag_zw", "🇿🇼"),
            ("england", "🏴󠁧󠁢󠁥󠁮󠁧󠁿"),
            ("scotland", "🏴󠁧󠁢󠁳󠁣󠁴󠁿"),
            ("wales", "🏴󠁧󠁢󠁷󠁬󠁳󠁿"),
        ],
    ),
];

pub fn unicode_char_by_name(name: &str) -> Option<&'static str> {
    for (_, list) in UNICODE_EMOJI_GROUPS {
        for &(n, ch) in *list {
            if n == name {
                return Some(ch);
            }
        }
    }
    for chunk in UNICODE_EMOJI_SHORTCODE_TABLE.split([';', '\n']) {
        let trimmed = chunk.trim();
        if let Some((glyph, shortcode)) = trimmed.split_once('=')
            && shortcode.trim() == name
            && !glyph.is_empty()
        {
            return Some(glyph);
        }
    }
    None
}

pub fn regional_indicator_letter(ch: char) -> Option<char> {
    let cp = ch as u32;
    if (0x1F1E6..=0x1F1FF).contains(&cp) {
        char::from_u32(b'A' as u32 + (cp - 0x1F1E6))
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionalIndicatorKind {
    Single(char),
    FlagPair(char, char),
}

pub fn parse_regional_indicator(raw: &str) -> Option<RegionalIndicatorKind> {
    let mut letters = [None; 3];
    let mut count = 0usize;
    for ch in raw.trim().chars() {
        if ch == '\u{FE0F}' {
            continue;
        }
        let letter = regional_indicator_letter(ch)?;
        if count >= 2 {
            return None;
        }
        letters[count] = Some(letter);
        count += 1;
    }
    match (count, letters[0], letters[1]) {
        (1, Some(a), _) => Some(RegionalIndicatorKind::Single(a)),
        (2, Some(a), Some(b)) => Some(RegionalIndicatorKind::FlagPair(a, b)),
        _ => None,
    }
}

pub fn flag_country_name(a: char, b: char) -> Option<&'static str> {
    match (a, b) {
        ('A', 'E') => Some("United Arab Emirates"),
        ('A', 'R') => Some("Argentina"),
        ('A', 'T') => Some("Austria"),
        ('A', 'U') => Some("Australia"),
        ('B', 'E') => Some("Belgium"),
        ('B', 'G') => Some("Bulgaria"),
        ('B', 'R') => Some("Brazil"),
        ('C', 'A') => Some("Canada"),
        ('C', 'H') => Some("Switzerland"),
        ('C', 'L') => Some("Chile"),
        ('C', 'N') => Some("China"),
        ('C', 'O') => Some("Colombia"),
        ('C', 'Z') => Some("Czechia"),
        ('D', 'E') => Some("Germany"),
        ('D', 'K') => Some("Denmark"),
        ('E', 'G') => Some("Egypt"),
        ('E', 'S') => Some("Spain"),
        ('E', 'U') => Some("European Union"),
        ('F', 'I') => Some("Finland"),
        ('F', 'R') => Some("France"),
        ('G', 'B') | ('U', 'K') => Some("United Kingdom"),
        ('G', 'R') => Some("Greece"),
        ('H', 'K') => Some("Hong Kong"),
        ('H', 'R') => Some("Croatia"),
        ('H', 'U') => Some("Hungary"),
        ('I', 'D') => Some("Indonesia"),
        ('I', 'E') => Some("Ireland"),
        ('I', 'L') => Some("Israel"),
        ('I', 'N') => Some("India"),
        ('I', 'S') => Some("Iceland"),
        ('I', 'T') => Some("Italy"),
        ('J', 'P') => Some("Japan"),
        ('K', 'R') => Some("South Korea"),
        ('M', 'X') => Some("Mexico"),
        ('M', 'Y') => Some("Malaysia"),
        ('N', 'G') => Some("Nigeria"),
        ('N', 'L') => Some("Netherlands"),
        ('N', 'O') => Some("Norway"),
        ('N', 'Z') => Some("New Zealand"),
        ('P', 'E') => Some("Peru"),
        ('P', 'H') => Some("Philippines"),
        ('P', 'L') => Some("Poland"),
        ('P', 'T') => Some("Portugal"),
        ('R', 'O') => Some("Romania"),
        ('R', 'S') => Some("Serbia"),
        ('R', 'U') => Some("Russia"),
        ('S', 'A') => Some("Saudi Arabia"),
        ('S', 'E') => Some("Sweden"),
        ('S', 'G') => Some("Singapore"),
        ('S', 'I') => Some("Slovenia"),
        ('S', 'K') => Some("Slovakia"),
        ('T', 'H') => Some("Thailand"),
        ('T', 'R') => Some("Turkey"),
        ('T', 'W') => Some("Taiwan"),
        ('U', 'A') => Some("Ukraine"),
        ('U', 'N') => Some("United Nations"),
        ('U', 'S') => Some("United States"),
        ('V', 'N') => Some("Vietnam"),
        ('Z', 'A') => Some("South Africa"),
        _ => None,
    }
}

fn strip_emoji_modifiers(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|&c| c != '\u{FE0F}' && !('\u{1F3FB}'..='\u{1F3FF}').contains(&c))
        .collect()
}

pub fn unicode_emoji_readable_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(ri) = parse_regional_indicator(trimmed) {
        return Some(match ri {
            RegionalIndicatorKind::Single(letter) => format!("Regional indicator {letter}"),
            RegionalIndicatorKind::FlagPair(a, b) => match flag_country_name(a, b) {
                Some(country) => format!("Flag: {country}"),
                None => format!("Flag: {a}{b}"),
            },
        });
    }
    let norm = strip_emoji_modifiers(trimmed);
    let norm_chars: Vec<char> = norm.chars().collect();
    if norm_chars.len() == 2
        && norm_chars[1] == '\u{20E3}'
        && (norm_chars[0].is_ascii_digit() || matches!(norm_chars[0], '#' | '*'))
    {
        return Some(format!("Keycap {}", norm_chars[0]));
    }
    for &(_, items) in UNICODE_EMOJI_GROUPS {
        for &(shortcode, glyph) in items {
            if glyph == trimmed || strip_emoji_modifiers(glyph) == norm {
                return Some(emoji_aria_label(shortcode));
            }
        }
    }
    let extra = match norm.as_str() {
        "✅" => "Check mark",
        "☑" => "Check box with check",
        "✔" => "Check mark",
        "❌" => "Cross mark",
        "❎" => "Cross mark button",
        "⭐" => "Star",
        "🌟" => "Glowing star",
        "🎉" => "Party popper",
        "🥳" => "Partying face",
        "💯" => "Hundred points",
        "🙏" => "Folded hands",
        "😎" => "Smiling face with sunglasses",
        "🤔" => "Thinking face",
        "😭" => "Loudly crying face",
        "😢" => "Crying face",
        "🥹" => "Face holding back tears",
        "💀" => "Skull",
        "☠" => "Skull and crossbones",
        "👏" => "Clapping hands",
        "💪" => "Flexed biceps",
        "🎮" => "Video game",
        "🎵" => "Musical note",
        "🎶" => "Musical notes",
        "🔗" => "Link",
        "📌" => "Pushpin",
        "✨" => "Sparkles",
        "⚡" => "High voltage",
        "⚠" => "Warning",
        "ℹ" => "Information",
        "◀" | "⬅" => "Previous",
        "▶" | "➡" => "Next",
        "⬆" => "Up arrow",
        "⬇" => "Down arrow",
        "🔄" => "Refresh",
        "🗑" => "Delete",
        "🧡" => "Orange heart",
        "💛" => "Yellow heart",
        "💚" => "Green heart",
        "💙" => "Blue heart",
        "💜" => "Purple heart",
        "🖤" => "Black heart",
        "🤍" => "White heart",
        "🤎" => "Brown heart",
        "💕" => "Two hearts",
        "💞" => "Revolving hearts",
        "💓" => "Beating heart",
        "💗" => "Growing heart",
        "💘" => "Heart with arrow",
        "💝" => "Heart with ribbon",
        "🫶" => "Heart hands",
        "🥰" => "Smiling face with hearts",
        "😘" => "Face blowing a kiss",
        "😁" => "Beaming face with smiling eyes",
        "😆" => "Grinning squinting face",
        "🙂" => "Slightly smiling face",
        "🙃" => "Upside-down face",
        "😇" => "Smiling face with halo",
        "🤩" => "Star-struck",
        "😜" => "Winking face with tongue",
        "🤪" => "Zany face",
        "🤗" => "Hugging face",
        "🤭" => "Face with hand over mouth",
        "🤫" => "Shushing face",
        "😏" => "Smirking face",
        "😬" => "Grimacing face",
        "😌" => "Relieved face",
        "😔" => "Pensive face",
        "😴" => "Sleeping face",
        "🤯" => "Exploding head",
        "😳" => "Flushed face",
        "🥺" => "Pleading face",
        "😮" => "Face with open mouth",
        "😲" => "Astonished face",
        "😤" => "Face with steam from nose",
        "😠" => "Angry face",
        "🤬" => "Face with symbols on mouth",
        "😈" => "Smiling face with horns",
        "💩" => "Pile of poo",
        "👻" => "Ghost",
        "👽" => "Alien",
        "🤖" => "Robot",
        "✌" => "Victory hand",
        "🤞" => "Crossed fingers",
        "🤟" => "Love-you gesture",
        "🤘" => "Sign of the horns",
        "🤙" => "Call me hand",
        "🤝" => "Handshake",
        "👀" => "Eyes",
        "🫡" => "Saluting face",
        "🫠" => "Melting face",
        "🫣" => "Face with peeking eye",
        "🔟" => "Keycap 10",
        "🏳" => "White flag",
        "🏴" => "Black flag",
        "🏁" => "Chequered flag",
        "🚩" => "Triangular flag",
        "🏳\u{200d}🌈" => "Rainbow flag",
        "🏳\u{200d}⚧" => "Transgender flag",
        "🏴\u{200d}☠" => "Pirate flag",
        "🎈" => "Balloon",
        "🎁" => "Wrapped gift",
        "🥇" => "First place medal",
        "🥈" => "Second place medal",
        "🥉" => "Third place medal",
        "🎯" => "Bullseye",
        "🍿" => "Popcorn",
        "👑" => "Crown",
        "💎" => "Gem stone",
        "📢" => "Loudspeaker",
        "📣" => "Megaphone",
        _ => {
            return unicode_emoji_shortcode_map()
                .get(norm.as_str())
                .map(|sc| emoji_aria_label(sc));
        }
    };
    Some(extra.into())
}

fn unicode_emoji_shortcode_map() -> &'static HashMap<&'static str, &'static str> {
    static MAP: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
        let mut out = HashMap::with_capacity(2048);
        for chunk in UNICODE_EMOJI_SHORTCODE_TABLE.split([';', '\n']) {
            let trimmed = chunk.trim();
            if let Some((glyph, shortcode)) = trimmed.split_once('=')
                && !glyph.is_empty()
                && !shortcode.is_empty()
            {
                out.entry(glyph).or_insert(shortcode);
            }
        }
        out
    });
    &MAP
}

const UNICODE_EMOJI_SHORTCODE_TABLE: &str = r#"
😀=grinning;😃=smiley;😄=smile;😁=grin;😆=laughing;😅=sweat_smile;🤣=rofl;😂=joy
🙂=slight_smile;🙃=upside_down;🫠=melting_face;😉=wink;😊=blush;😇=innocent;🥰=smiling_face_with_3_hearts;😍=heart_eyes
🤩=star_struck;😘=kissing_heart;😗=kissing;☺=relaxed;😚=kissing_closed_eyes;😙=kissing_smiling_eyes;🥲=smiling_face_with_tear;😋=yum
😛=stuck_out_tongue;😜=stuck_out_tongue_winking_eye;🤪=zany_face;😝=stuck_out_tongue_closed_eyes;🤑=money_mouth;🤗=hugging;🤭=face_with_hand_over_mouth;🫢=face_with_open_eyes_and_hand_over_mouth
🫣=face_with_peeking_eye;🤫=shushing_face;🤔=thinking;🫡=saluting_face;🤐=zipper_mouth;🤨=face_with_raised_eyebrow;😐=neutral_face;😑=expressionless
😶=no_mouth;🫥=dotted_line_face;😶‍🌫=face_in_clouds;😏=smirk;😒=unamused;🙄=rolling_eyes;😬=grimacing;😮‍💨=face_exhaling
🤥=lying_face;🫨=shaking_face;😌=relieved;😔=pensive;😪=sleepy;🤤=drooling_face;😴=sleeping;😷=mask
🤒=thermometer_face;🤕=head_bandage;🤢=nauseated_face;🤮=face_vomiting;🤧=sneezing_face;🥵=hot_face;🥶=cold_face;🥴=woozy_face
😵=dizzy_face;😵‍💫=face_with_spiral_eyes;🤯=exploding_head;🤠=cowboy;🥳=partying_face;🥸=disguised_face;😎=sunglasses;🤓=nerd
🧐=face_with_monocle;😕=confused;🫤=face_with_diagonal_mouth;😟=worried;🙁=slight_frown;☹=frowning2;😮=open_mouth;😯=hushed
😲=astonished;😳=flushed;🥺=pleading_face;🥹=face_holding_back_tears;😦=frowning;😧=anguished;😨=fearful;😰=cold_sweat
😥=disappointed_relieved;😢=cry;😭=sob;😱=scream;😖=confounded;😣=persevere;😞=disappointed;😓=sweat
😩=weary;😫=tired_face;🥱=yawning_face;😤=triumph;😡=rage;😠=angry;🤬=face_with_symbols_over_mouth;😈=smiling_imp
👿=imp;💀=skull;☠=skull_crossbones;💩=poop;🤡=clown;👹=japanese_ogre;👺=japanese_goblin;👻=ghost
👽=alien;👾=space_invader;🤖=robot;😺=smiley_cat;😸=smile_cat;😹=joy_cat;😻=heart_eyes_cat;😼=smirk_cat
😽=kissing_cat;🙀=scream_cat;😿=crying_cat_face;😾=pouting_cat;🙈=see_no_evil;🙉=hear_no_evil;🙊=speak_no_evil;💌=love_letter
💘=cupid;💝=gift_heart;💖=sparkling_heart;💗=heartpulse;💓=heartbeat;💞=revolving_hearts;💕=two_hearts;💟=heart_decoration
❣=heart_exclamation;💔=broken_heart;❤‍🔥=heart_on_fire;❤‍🩹=mending_heart;❤=heart;🩷=pink_heart;🧡=orange_heart;💛=yellow_heart
💚=green_heart;💙=blue_heart;🩵=light_blue_heart;💜=purple_heart;🤎=brown_heart;🖤=black_heart;🩶=grey_heart;🤍=white_heart
💋=kiss;💯=100;💢=anger;💥=boom;💫=dizzy;💦=sweat_drops;💨=dash;🕳=hole
💬=speech_balloon;👁‍🗨=eye_in_speech_bubble;🗨=speech_left;🗯=anger_right;💭=thought_balloon;💤=zzz;👋=wave;🤚=raised_back_of_hand
🖐=hand_splayed;✋=raised_hand;🖖=vulcan;🫱=rightwards_hand;🫲=leftwards_hand;🫳=palm_down_hand;🫴=palm_up_hand;🫷=leftwards_pushing_hand
🫸=rightwards_pushing_hand;👌=ok_hand;🤌=pinched_fingers;🤏=pinching_hand;✌=victory_hand;🤞=fingers_crossed;🫰=hand_with_index_finger_and_thumb_crossed;🤟=love_you_gesture
🤘=metal;🤙=call_me;👈=point_left;👉=point_right;👆=point_up_2;🖕=middle_finger;👇=point_down;☝=point_up
🫵=index_pointing_at_the_viewer;👍=thumbsup;👎=thumbsdown;✊=fist;👊=punch;🤛=left_facing_fist;🤜=right_facing_fist;👏=clap
🙌=raised_hands;🫶=heart_hands;👐=open_hands;🤲=palms_up_together;🤝=handshake;🙏=pray;✍=writing_hand;💅=nail_care
🤳=selfie;💪=muscle;🦾=mechanical_arm;🦿=mechanical_leg;🦵=leg;🦶=foot;👂=ear;🦻=ear_with_hearing_aid
👃=nose;🧠=brain;🫀=anatomical_heart;🫁=lungs;🦷=tooth;🦴=bone;👀=eyes;👁=eye
👅=tongue;👄=lips;🫦=biting_lip;👶=baby;🧒=child;👦=boy;👧=girl;🧑=adult
👱=blond_haired_person;👨=man;🧔=bearded_person;🧔‍♂=man_beard;🧔‍♀=woman_beard;👨‍🦰=man_red_haired;👨‍🦱=man_curly_haired;👨‍🦳=man_white_haired
👨‍🦲=man_bald;👩=woman;👩‍🦰=woman_red_haired;🧑‍🦰=person_red_hair;👩‍🦱=woman_curly_haired;🧑‍🦱=person_curly_hair;👩‍🦳=woman_white_haired;🧑‍🦳=person_white_hair
👩‍🦲=woman_bald;🧑‍🦲=person_bald;👱‍♀=blond_haired_woman;👱‍♂=blond_haired_man;🧓=older_adult;👴=older_man;👵=older_woman;🙍=person_frowning
🙍‍♂=man_frowning;🙍‍♀=woman_frowning;🙎=person_pouting;🙎‍♂=man_pouting;🙎‍♀=woman_pouting;🙅=person_gesturing_no;🙅‍♂=man_gesturing_no;🙅‍♀=woman_gesturing_no
🙆=person_gesturing_ok;🙆‍♂=man_gesturing_ok;🙆‍♀=woman_gesturing_ok;💁=person_tipping_hand;💁‍♂=man_tipping_hand;💁‍♀=woman_tipping_hand;🙋=person_raising_hand;🙋‍♂=man_raising_hand
🙋‍♀=woman_raising_hand;🧏=deaf_person;🧏‍♂=deaf_man;🧏‍♀=deaf_woman;🙇=person_bowing;🙇‍♂=man_bowing;🙇‍♀=woman_bowing;🤦=person_facepalming
🤦‍♂=man_facepalming;🤦‍♀=woman_facepalming;🤷=person_shrugging;🤷‍♂=man_shrugging;🤷‍♀=woman_shrugging;🧑‍⚕=health_worker;👨‍⚕=man_health_worker;👩‍⚕=woman_health_worker
🧑‍🎓=student;👨‍🎓=man_student;👩‍🎓=woman_student;🧑‍🏫=teacher;👨‍🏫=man_teacher;👩‍🏫=woman_teacher;🧑‍⚖=judge;👨‍⚖=man_judge
👩‍⚖=woman_judge;🧑‍🌾=farmer;👨‍🌾=man_farmer;👩‍🌾=woman_farmer;🧑‍🍳=cook;👨‍🍳=man_cook;👩‍🍳=woman_cook;🧑‍🔧=mechanic
👨‍🔧=man_mechanic;👩‍🔧=woman_mechanic;🧑‍🏭=factory_worker;👨‍🏭=man_factory_worker;👩‍🏭=woman_factory_worker;🧑‍💼=office_worker;👨‍💼=man_office_worker;👩‍💼=woman_office_worker
🧑‍🔬=scientist;👨‍🔬=man_scientist;👩‍🔬=woman_scientist;🧑‍💻=technologist;👨‍💻=man_technologist;👩‍💻=woman_technologist;🧑‍🎤=singer;👨‍🎤=man_singer
👩‍🎤=woman_singer;🧑‍🎨=artist;👨‍🎨=man_artist;👩‍🎨=woman_artist;🧑‍✈=pilot;👨‍✈=man_pilot;👩‍✈=woman_pilot;🧑‍🚀=astronaut
👨‍🚀=man_astronaut;👩‍🚀=woman_astronaut;🧑‍🚒=firefighter;👨‍🚒=man_firefighter;👩‍🚒=woman_firefighter;👮=police_officer;👮‍♂=man_police_officer;👮‍♀=woman_police_officer
🕵=detective;🕵‍♂=man_detective;🕵‍♀=woman_detective;💂=guard;💂‍♂=man_guard;💂‍♀=woman_guard;🥷=ninja;👷=construction_worker
👷‍♂=man_construction_worker;👷‍♀=woman_construction_worker;🫅=person_with_crown;🤴=prince;👸=princess;👳=person_wearing_turban;👳‍♂=man_wearing_turban;👳‍♀=woman_wearing_turban
👲=man_with_chinese_cap;🧕=woman_with_headscarf;🤵=person_in_tuxedo;🤵‍♂=man_in_tuxedo;🤵‍♀=woman_in_tuxedo;👰=person_with_veil;👰‍♂=man_with_veil;👰‍♀=woman_with_veil
🤰=pregnant_woman;🫃=pregnant_man;🫄=pregnant_person;🤱=breast_feeding;👩‍🍼=woman_feeding_baby;👨‍🍼=man_feeding_baby;🧑‍🍼=person_feeding_baby;👼=angel
🎅=santa;🤶=mrs_claus;🧑‍🎄=mx_claus;🦸=superhero;🦸‍♂=man_superhero;🦸‍♀=woman_superhero;🦹=supervillain;🦹‍♂=man_supervillain
🦹‍♀=woman_supervillain;🧙=mage;🧙‍♂=man_mage;🧙‍♀=woman_mage;🧚=fairy;🧚‍♂=man_fairy;🧚‍♀=woman_fairy;🧛=vampire
🧛‍♂=man_vampire;🧛‍♀=woman_vampire;🧜=merperson;🧜‍♂=merman;🧜‍♀=mermaid;🧝=elf;🧝‍♂=man_elf;🧝‍♀=woman_elf
🧞=genie;🧞‍♂=man_genie;🧞‍♀=woman_genie;🧟=zombie;🧟‍♂=man_zombie;🧟‍♀=woman_zombie;🧌=troll;💆=person_getting_massage
💆‍♂=man_getting_face_massage;💆‍♀=woman_getting_face_massage;💇=person_getting_haircut;💇‍♂=man_getting_haircut;💇‍♀=woman_getting_haircut;🚶=person_walking;🚶‍♂=man_walking;🚶‍♀=woman_walking
🧍=person_standing;🧍‍♂=man_standing;🧍‍♀=woman_standing;🧎=person_kneeling;🧎‍♂=man_kneeling;🧎‍♀=woman_kneeling;🧑‍🦯=person_with_probing_cane;👨‍🦯=man_with_probing_cane
👩‍🦯=woman_with_probing_cane;🧑‍🦼=person_in_motorized_wheelchair;👨‍🦼=man_in_motorized_wheelchair;👩‍🦼=woman_in_motorized_wheelchair;🧑‍🦽=person_in_manual_wheelchair;👨‍🦽=man_in_manual_wheelchair;👩‍🦽=woman_in_manual_wheelchair;🏃=person_running
🏃‍♂=man_running;🏃‍♀=woman_running;💃=dancer;🕺=man_dancing;🕴=levitate;👯=people_with_bunny_ears_partying;👯‍♂=men_with_bunny_ears_partying;👯‍♀=women_with_bunny_ears_partying
🧖=person_in_steamy_room;🧖‍♂=man_in_steamy_room;🧖‍♀=woman_in_steamy_room;🧗=person_climbing;🧗‍♂=man_climbing;🧗‍♀=woman_climbing;🤺=person_fencing;🏇=horse_racing
⛷=skier;🏂=snowboarder;🏌=person_golfing;🏌‍♂=man_golfing;🏌‍♀=woman_golfing;🏄=person_surfing;🏄‍♂=man_surfing;🏄‍♀=woman_surfing
🚣=person_rowing_boat;🚣‍♂=man_rowing_boat;🚣‍♀=woman_rowing_boat;🏊=person_swimming;🏊‍♂=man_swimming;🏊‍♀=woman_swimming;⛹=person_bouncing_ball;⛹‍♂=man_bouncing_ball
⛹‍♀=woman_bouncing_ball;🏋=person_lifting_weights;🏋‍♂=man_lifting_weights;🏋‍♀=woman_lifting_weights;🚴=person_biking;🚴‍♂=man_biking;🚴‍♀=woman_biking;🚵=person_mountain_biking
🚵‍♂=man_mountain_biking;🚵‍♀=woman_mountain_biking;🤸=person_doing_cartwheel;🤸‍♂=man_cartwheeling;🤸‍♀=woman_cartwheeling;🤼=people_wrestling;🤼‍♂=men_wrestling;🤼‍♀=women_wrestling
🤽=person_playing_water_polo;🤽‍♂=man_playing_water_polo;🤽‍♀=woman_playing_water_polo;🤾=person_playing_handball;🤾‍♂=man_playing_handball;🤾‍♀=woman_playing_handball;🤹=person_juggling;🤹‍♂=man_juggling
🤹‍♀=woman_juggling;🧘=person_in_lotus_position;🧘‍♂=man_in_lotus_position;🧘‍♀=woman_in_lotus_position;🛀=bath;🛌=sleeping_accommodation;🧑‍🤝‍🧑=people_holding_hands;👭=two_women_holding_hands
👫=couple;👬=two_men_holding_hands;💏=couplekiss;👩‍❤‍💋‍👨=kiss_woman_man;👨‍❤‍💋‍👨=kiss_mm;👩‍❤‍💋‍👩=kiss_ww;💑=couple_with_heart;👩‍❤‍👨=couple_with_heart_woman_man
👨‍❤‍👨=couple_mm;👩‍❤‍👩=couple_ww;👨‍👩‍👦=family_man_woman_boy;👨‍👩‍👧=family_mwg;👨‍👩‍👧‍👦=family_mwgb;👨‍👩‍👦‍👦=family_mwbb;👨‍👩‍👧‍👧=family_mwgg;👨‍👨‍👦=family_mmb
👨‍👨‍👧=family_mmg;👨‍👨‍👧‍👦=family_mmgb;👨‍👨‍👦‍👦=family_mmbb;👨‍👨‍👧‍👧=family_mmgg;👩‍👩‍👦=family_wwb;👩‍👩‍👧=family_wwg;👩‍👩‍👧‍👦=family_wwgb;👩‍👩‍👦‍👦=family_wwbb
👩‍👩‍👧‍👧=family_wwgg;👨‍👦=family_man_boy;👨‍👦‍👦=family_man_boy_boy;👨‍👧=family_man_girl;👨‍👧‍👦=family_man_girl_boy;👨‍👧‍👧=family_man_girl_girl;👩‍👦=family_woman_boy;👩‍👦‍👦=family_woman_boy_boy
👩‍👧=family_woman_girl;👩‍👧‍👦=family_woman_girl_boy;👩‍👧‍👧=family_woman_girl_girl;🗣=speaking_head;👤=bust_in_silhouette;👥=busts_in_silhouette;🫂=people_hugging;👪=family
👣=footprints;🐵=monkey_face;🐒=monkey;🦍=gorilla;🦧=orangutan;🐶=dog;🐕=dog2;🦮=guide_dog
🐕‍🦺=service_dog;🐩=poodle;🐺=wolf;🦊=fox;🦝=raccoon;🐱=cat;🐈=cat2;🐈‍⬛=black_cat
🦁=lion_face;🐯=tiger;🐅=tiger2;🐆=leopard;🐴=horse;🫎=moose;🫏=donkey;🐎=racehorse
🦄=unicorn;🦓=zebra;🦌=deer;🦬=bison;🐮=cow;🐂=ox;🐃=water_buffalo;🐄=cow2
🐷=pig;🐖=pig2;🐗=boar;🐽=pig_nose;🐏=ram;🐑=sheep;🐐=goat;🐪=dromedary_camel
🐫=camel;🦙=llama;🦒=giraffe;🐘=elephant;🦣=mammoth;🦏=rhino;🦛=hippopotamus;🐭=mouse
🐁=mouse2;🐀=rat;🐹=hamster;🐰=rabbit;🐇=rabbit2;🐿=chipmunk;🦫=beaver;🦔=hedgehog
🦇=bat;🐻=bear;🐻‍❄=polar_bear;🐨=koala;🐼=panda_face;🦥=sloth;🦦=otter;🦨=skunk
🦘=kangaroo;🦡=badger;🐾=feet;🦃=turkey;🐔=chicken;🐓=rooster;🐣=hatching_chick;🐤=baby_chick
🐥=hatched_chick;🐦=bird;🐧=penguin;🕊=dove;🦅=eagle;🦆=duck;🦢=swan;🦉=owl
🦤=dodo;🪶=feather;🦩=flamingo;🦚=peacock;🦜=parrot;🪽=wing;🐦‍⬛=black_bird;🪿=goose
🐸=frog;🐊=crocodile;🐢=turtle;🦎=lizard;🐍=snake;🐲=dragon_face;🐉=dragon;🦕=sauropod
🦖=t_rex;🐳=whale;🐋=whale2;🐬=dolphin;🦭=seal;🐟=fish;🐠=tropical_fish;🐡=blowfish
🦈=shark;🐙=octopus;🐚=shell;🪸=coral;🪼=jellyfish;🦀=crab;🦞=lobster;🦐=shrimp
🦑=squid;🦪=oyster;🐌=snail;🦋=butterfly;🐛=bug;🐜=ant;🐝=bee;🪲=beetle
🐞=lady_beetle;🦗=cricket;🪳=cockroach;🕷=spider;🕸=spider_web;🦂=scorpion;🦟=mosquito;🪰=fly
🪱=worm;🦠=microbe;💐=bouquet;🌸=cherry_blossom;💮=white_flower;🪷=lotus;🏵=rosette;🌹=rose
🥀=wilted_flower;🌺=hibiscus;🌻=sunflower;🌼=blossom;🌷=tulip;🪻=hyacinth;🌱=seedling;🪴=potted_plant
🌲=evergreen_tree;🌳=deciduous_tree;🌴=palm_tree;🌵=cactus;🌾=ear_of_rice;🌿=herb;☘=shamrock;🍀=four_leaf_clover
🍁=maple_leaf;🍂=fallen_leaf;🍃=leaves;🪹=empty_nest;🪺=nest_with_eggs;🍄=mushroom;🍇=grapes;🍈=melon
🍉=watermelon;🍊=tangerine;🍋=lemon;🍌=banana;🍍=pineapple;🥭=mango;🍎=apple;🍏=green_apple
🍐=pear;🍑=peach;🍒=cherries;🍓=strawberry;🫐=blueberries;🥝=kiwi;🍅=tomato;🫒=olive
🥥=coconut;🥑=avocado;🍆=eggplant;🥔=potato;🥕=carrot;🌽=corn;🌶=hot_pepper;🫑=bell_pepper
🥒=cucumber;🥬=leafy_green;🥦=broccoli;🧄=garlic;🧅=onion;🥜=peanuts;🫘=beans;🌰=chestnut
🫚=ginger_root;🫛=pea_pod;🍞=bread;🥐=croissant;🥖=french_bread;🫓=flatbread;🥨=pretzel;🥯=bagel
🥞=pancakes;🧇=waffle;🧀=cheese;🍖=meat_on_bone;🍗=poultry_leg;🥩=cut_of_meat;🥓=bacon;🍔=hamburger
🍟=fries;🍕=pizza;🌭=hotdog;🥪=sandwich;🌮=taco;🌯=burrito;🫔=tamale;🥙=stuffed_flatbread
🧆=falafel;🥚=egg;🍳=cooking;🥘=shallow_pan_of_food;🍲=stew;🫕=fondue;🥣=bowl_with_spoon;🥗=salad
🍿=popcorn;🧈=butter;🧂=salt;🥫=canned_food;🍱=bento;🍘=rice_cracker;🍙=rice_ball;🍚=rice
🍛=curry;🍜=ramen;🍝=spaghetti;🍠=sweet_potato;🍢=oden;🍣=sushi;🍤=fried_shrimp;🍥=fish_cake
🥮=moon_cake;🍡=dango;🥟=dumpling;🥠=fortune_cookie;🥡=takeout_box;🍦=icecream;🍧=shaved_ice;🍨=ice_cream
🍩=doughnut;🍪=cookie;🎂=birthday;🍰=cake;🧁=cupcake;🥧=pie;🍫=chocolate_bar;🍬=candy
🍭=lollipop;🍮=custard;🍯=honey_pot;🍼=baby_bottle;🥛=milk;☕=coffee;🫖=teapot;🍵=tea
🍶=sake;🍾=champagne;🍷=wine_glass;🍸=cocktail;🍹=tropical_drink;🍺=beer;🍻=beers;🥂=champagne_glass
🥃=tumbler_glass;🫗=pouring_liquid;🥤=cup_with_straw;🧋=bubble_tea;🧃=beverage_box;🧉=mate;🧊=ice_cube;🥢=chopsticks
🍽=fork_knife_plate;🍴=fork_and_knife;🥄=spoon;🔪=knife;🫙=jar;🏺=amphora;🎃=jack_o_lantern;🎄=christmas_tree
🎆=fireworks;🎇=sparkler;🧨=firecracker;✨=sparkles;🎈=balloon;🎉=tada;🎊=confetti_ball;🎋=tanabata_tree
🎍=bamboo;🎎=dolls;🎏=flags;🎐=wind_chime;🎑=rice_scene;🧧=red_envelope;🎀=ribbon;🎁=gift
🎗=reminder_ribbon;🎟=tickets;🎫=ticket;🎖=military_medal;🏆=trophy;🏅=medal;🥇=first_place;🥈=second_place
🥉=third_place;⚽=soccer;⚾=baseball;🥎=softball;🏀=basketball;🏐=volleyball;🏈=football;🏉=rugby_football
🎾=tennis;🥏=flying_disc;🎳=bowling;🏏=cricket_game;🏑=field_hockey;🏒=hockey;🥍=lacrosse;🏓=ping_pong
🏸=badminton;🥊=boxing_glove;🥋=martial_arts_uniform;🥅=goal;⛳=golf;⛸=ice_skate;🎣=fishing_pole_and_fish;🤿=diving_mask
🎽=running_shirt_with_sash;🎿=ski;🛷=sled;🥌=curling_stone;🎯=dart;🪀=yo_yo;🪁=kite;🔫=gun
🎱=8ball;🔮=crystal_ball;🪄=magic_wand;🎮=video_game;🕹=joystick;🎰=slot_machine;🎲=game_die;🧩=jigsaw
🧸=teddy_bear;🪅=piñata;🪩=mirror_ball;🪆=nesting_dolls;♠=spades;♥=hearts;♦=diamonds;♣=clubs
♟=chess_pawn;🃏=black_joker;🀄=mahjong;🎴=flower_playing_cards;🎭=performing_arts;🖼=frame_photo;🎨=art;🧵=thread
🪡=sewing_needle;🧶=yarn;🪢=knot;🌍=earth_africa;🌎=earth_americas;🌏=earth_asia;🌐=globe_with_meridians;🗺=map
🗾=japan;🧭=compass;🏔=mountain_snow;⛰=mountain;🌋=volcano;🗻=mount_fuji;🏕=camping;🏖=beach
🏜=desert;🏝=island;🏞=park;🏟=stadium;🏛=classical_building;🏗=construction_site;🧱=bricks;🪨=rock
🪵=wood;🛖=hut;🏘=homes;🏚=house_abandoned;🏠=house;🏡=house_with_garden;🏢=office;🏣=post_office
🏤=european_post_office;🏥=hospital;🏦=bank;🏨=hotel;🏩=love_hotel;🏪=convenience_store;🏫=school;🏬=department_store
🏭=factory;🏯=japanese_castle;🏰=european_castle;💒=wedding;🗼=tokyo_tower;🗽=statue_of_liberty;⛪=church;🕌=mosque
🛕=hindu_temple;🕍=synagogue;⛩=shinto_shrine;🕋=kaaba;⛲=fountain;⛺=tent;🌁=foggy;🌃=night_with_stars
🏙=cityscape;🌄=sunrise_over_mountains;🌅=sunrise;🌆=city_dusk;🌇=city_sunset;🌉=bridge_at_night;♨=hotsprings;🎠=carousel_horse
🛝=playground_slide;🎡=ferris_wheel;🎢=roller_coaster;💈=barber;🎪=circus_tent;🚂=steam_locomotive;🚃=railway_car;🚄=bullettrain_side
🚅=bullettrain_front;🚆=train2;🚇=metro;🚈=light_rail;🚉=station;🚊=tram;🚝=monorail;🚞=mountain_railway
🚋=train;🚌=bus;🚍=oncoming_bus;🚎=trolleybus;🚐=minibus;🚑=ambulance;🚒=fire_engine;🚓=police_car
🚔=oncoming_police_car;🚕=taxi;🚖=oncoming_taxi;🚗=red_car;🚘=oncoming_automobile;🚙=blue_car;🛻=pickup_truck;🚚=truck
🚛=articulated_lorry;🚜=tractor;🏎=race_car;🏍=motorcycle;🛵=motor_scooter;🦽=manual_wheelchair;🦼=motorized_wheelchair;🛺=auto_rickshaw
🚲=bike;🛴=scooter;🛹=skateboard;🛼=roller_skate;🚏=busstop;🛣=motorway;🛤=railway_track;🛢=oil
⛽=fuelpump;🛞=wheel;🚨=rotating_light;🚥=traffic_light;🚦=vertical_traffic_light;🛑=octagonal_sign;🚧=construction;⚓=anchor
🛟=ring_buoy;⛵=sailboat;🛶=canoe;🚤=speedboat;🛳=cruise_ship;⛴=ferry;🛥=motorboat;🚢=ship
✈=airplane;🛩=airplane_small;🛫=airplane_departure;🛬=airplane_arriving;🪂=parachute;💺=seat;🚁=helicopter;🚟=suspension_railway
🚠=mountain_cableway;🚡=aerial_tramway;🛰=satellite_orbital;🚀=rocket;🛸=flying_saucer;🛎=bellhop;🧳=luggage;⌛=hourglass
⏳=hourglass_flowing_sand;⌚=watch;⏰=alarm_clock;⏱=stopwatch;⏲=timer;🕰=clock;🕛=clock12;🕧=clock1230
🕐=clock1;🕜=clock130;🕑=clock2;🕝=clock230;🕒=clock3;🕞=clock330;🕓=clock4;🕟=clock430
🕔=clock5;🕠=clock530;🕕=clock6;🕡=clock630;🕖=clock7;🕢=clock730;🕗=clock8;🕣=clock830
🕘=clock9;🕤=clock930;🕙=clock10;🕥=clock1030;🕚=clock11;🕦=clock1130;🌑=new_moon;🌒=waxing_crescent_moon
🌓=first_quarter_moon;🌔=waxing_gibbous_moon;🌕=full_moon;🌖=waning_gibbous_moon;🌗=last_quarter_moon;🌘=waning_crescent_moon;🌙=crescent_moon;🌚=new_moon_with_face
🌛=first_quarter_moon_with_face;🌜=last_quarter_moon_with_face;🌡=thermometer;☀=sunny;🌝=full_moon_with_face;🌞=sun_with_face;🪐=ringed_planet;⭐=star
🌟=star2;🌠=stars;🌌=milky_way;☁=cloud;⛅=partly_sunny;⛈=thunder_cloud_rain;🌤=white_sun_small_cloud;🌥=white_sun_cloud
🌦=white_sun_rain_cloud;🌧=cloud_rain;🌨=cloud_snow;🌩=cloud_lightning;🌪=cloud_tornado;🌫=fog;🌬=wind_blowing_face;🌀=cyclone
🌈=rainbow;🌂=closed_umbrella;☂=umbrella2;☔=umbrella;⛱=beach_umbrella;⚡=zap;❄=snowflake;☃=snowman2
⛄=snowman;☄=comet;🔥=fire;💧=droplet;🌊=ocean;👓=eyeglasses;🕶=dark_sunglasses;🥽=goggles
🥼=lab_coat;🦺=safety_vest;👔=necktie;👕=shirt;👖=jeans;🧣=scarf;🧤=gloves;🧥=coat
🧦=socks;👗=dress;👘=kimono;🥻=sari;🩱=one_piece_swimsuit;🩲=briefs;🩳=shorts;👙=bikini
👚=womans_clothes;🪭=folding_hand_fan;👛=purse;👜=handbag;👝=pouch;🛍=shopping_bags;🎒=school_satchel;🩴=thong_sandal
👞=mans_shoe;👟=athletic_shoe;🥾=hiking_boot;🥿=womans_flat_shoe;👠=high_heel;👡=sandal;🩰=ballet_shoes;👢=boot
🪮=hair_pick;👑=crown;👒=womans_hat;🎩=tophat;🎓=mortar_board;🧢=billed_cap;🪖=military_helmet;⛑=helmet_with_cross
📿=prayer_beads;💄=lipstick;💍=ring;💎=gem;🔇=mute;🔈=speaker;🔉=sound;🔊=loud_sound
📢=loudspeaker;📣=mega;📯=postal_horn;🔔=bell;🔕=no_bell;🎼=musical_score;🎵=musical_note;🎶=notes
🎙=microphone2;🎚=level_slider;🎛=control_knobs;🎤=microphone;🎧=headphones;📻=radio;🎷=saxophone;🎺=trumpet
🪗=accordion;🎸=guitar;🎹=musical_keyboard;🎻=violin;🪕=banjo;🥁=drum;🪘=long_drum;🪇=maracas
🪈=flute;📱=mobile_phone;📲=calling;☎=telephone;📞=telephone_receiver;📟=pager;📠=fax;🔋=battery
🪫=low_battery;🔌=electric_plug;💻=computer;🖥=desktop;🖨=printer;⌨=keyboard;🖱=mouse_three_button;🖲=trackball
💽=minidisc;💾=floppy_disk;💿=optical_disk;📀=dvd;🧮=abacus;🎥=movie_camera;🎞=film_frames;📽=projector
🎬=clapper;📺=television;📷=camera;📸=camera_with_flash;📹=video_camera;📼=vhs;🔍=mag;🔎=mag_right
🕯=candle;💡=bulb;🔦=flashlight;🏮=izakaya_lantern;🪔=diya_lamp;📔=notebook_with_decorative_cover;📕=closed_book;📖=book
📗=green_book;📘=blue_book;📙=orange_book;📚=books;📓=notebook;📒=ledger;📃=page_with_curl;📜=scroll
📄=page_facing_up;📰=newspaper;🗞=newspaper2;📑=bookmark_tabs;🔖=bookmark;🏷=label;🪙=coin;💰=moneybag
💴=yen;💵=dollar;💶=euro;💷=pound;💸=money_with_wings;💳=credit_card;🧾=receipt;💹=chart
✉=envelope;📧=e_mail;📨=incoming_envelope;📩=envelope_with_arrow;📤=outbox_tray;📥=inbox_tray;📦=package;📫=mailbox
📪=mailbox_closed;📬=mailbox_with_mail;📭=mailbox_with_no_mail;📮=postbox;🗳=ballot_box;✏=pencil2;✒=black_nib;🖋=pen_fountain
🖊=pen_ballpoint;🖌=paintbrush;🖍=crayon;📝=pencil;💼=briefcase;📁=file_folder;📂=open_file_folder;🗂=dividers
📅=date;📆=calendar;🗒=notepad_spiral;🗓=calendar_spiral;📇=card_index;📈=chart_with_upwards_trend;📉=chart_with_downwards_trend;📊=bar_chart
📋=clipboard;📌=pushpin;📍=round_pushpin;📎=paperclip;🖇=paperclips;📏=straight_ruler;📐=triangular_ruler;✂=scissors
🗃=card_box;🗄=file_cabinet;🗑=wastebasket;🔒=lock;🔓=unlock;🔏=lock_with_ink_pen;🔐=closed_lock_with_key;🔑=key
🗝=key2;🔨=hammer;🪓=axe;⛏=pick;⚒=hammer_pick;🛠=tools;🗡=dagger;⚔=crossed_swords
💣=bomb;🪃=boomerang;🏹=bow_and_arrow;🛡=shield;🪚=carpentry_saw;🔧=wrench;🪛=screwdriver;🔩=nut_and_bolt
⚙=gear;🗜=compression;⚖=scales;🦯=probing_cane;🔗=link;⛓=chains;🪝=hook;🧰=toolbox
🧲=magnet;🪜=ladder;⚗=alembic;🧪=test_tube;🧫=petri_dish;🧬=dna;🔬=microscope;🔭=telescope
📡=satellite;💉=syringe;🩸=drop_of_blood;💊=pill;🩹=adhesive_bandage;🩼=crutch;🩺=stethoscope;🩻=x_ray
🚪=door;🛗=elevator;🪞=mirror;🪟=window;🛏=bed;🛋=couch;🪑=chair;🚽=toilet
🪠=plunger;🚿=shower;🛁=bathtub;🪤=mouse_trap;🪒=razor;🧴=squeeze_bottle;🧷=safety_pin;🧹=broom
🧺=basket;🧻=roll_of_paper;🪣=bucket;🧼=soap;🫧=bubbles;🪥=toothbrush;🧽=sponge;🧯=fire_extinguisher
🛒=shopping_cart;🚬=smoking;⚰=coffin;🪦=headstone;⚱=urn;🧿=nazar_amulet;🪬=hamsa;🗿=moyai
🪧=placard;🪪=identification_card;🏧=atm;🚮=put_litter_in_its_place;🚰=potable_water;♿=wheelchair;🚹=mens;🚺=womens
🚻=restroom;🚼=baby_symbol;🚾=water_closet;🛂=passport_control;🛃=customs;🛄=baggage_claim;🛅=left_luggage;⚠=warning
🚸=children_crossing;⛔=no_entry;🚫=no_entry_sign;🚳=no_bicycles;🚭=no_smoking;🚯=do_not_litter;🚱=non_potable_water;🚷=no_pedestrians
📵=no_mobile_phones;🔞=underage;☢=radioactive;☣=biohazard;⬆=arrow_up;↗=arrow_upper_right;➡=arrow_right;↘=arrow_lower_right
⬇=arrow_down;↙=arrow_lower_left;⬅=arrow_left;↖=arrow_upper_left;↕=arrow_up_down;↔=left_right_arrow;↩=leftwards_arrow_with_hook;↪=arrow_right_hook
⤴=arrow_heading_up;⤵=arrow_heading_down;🔃=arrows_clockwise;🔄=arrows_counterclockwise;🔙=back;🔚=end;🔛=on_arrow;🔜=soon
🔝=top;🛐=place_of_worship;⚛=atom;🕉=om_symbol;✡=star_of_david;☸=wheel_of_dharma;☯=yin_yang;✝=cross
☦=orthodox_cross;☪=star_and_crescent;☮=peace;🕎=menorah;🔯=six_pointed_star;🪯=khanda;♈=aries;♉=taurus
♊=gemini;♋=cancer;♌=leo;♍=virgo;♎=libra;♏=scorpius;♐=sagittarius;♑=capricorn
♒=aquarius;♓=pisces;⛎=ophiuchus;🔀=twisted_rightwards_arrows;🔁=repeat;🔂=repeat_one;▶=arrow_forward;⏩=fast_forward
⏭=track_next;⏯=play_pause;◀=arrow_backward;⏪=rewind;⏮=track_previous;🔼=arrow_up_small;⏫=arrow_double_up;🔽=arrow_down_small
⏬=arrow_double_down;⏸=pause_button;⏹=stop_button;⏺=record_button;⏏=eject;🎦=cinema;🔅=low_brightness;🔆=high_brightness
📶=signal_strength;🛜=wireless;📳=vibration_mode;📴=mobile_phone_off;♀=female_sign;♂=male_sign;⚧=transgender_symbol;✖=heavy_multiplication_x
➕=heavy_plus_sign;➖=heavy_minus_sign;➗=heavy_division_sign;🟰=heavy_equals_sign;♾=infinity;‼=bangbang;⁉=interrobang;❓=question
❔=grey_question;❕=grey_exclamation;❗=exclamation;〰=wavy_dash;💱=currency_exchange;💲=heavy_dollar_sign;⚕=medical_symbol;♻=recycle
⚜=fleur_de_lis;🔱=trident;📛=name_badge;🔰=beginner;⭕=o;✅=white_check_mark;☑=ballot_box_with_check;✔=heavy_check_mark
❌=cross_mark;❎=negative_squared_cross_mark;➰=curly_loop;➿=loop;〽=part_alternation_mark;✳=eight_spoked_asterisk;✴=eight_pointed_black_star;❇=sparkle
©=copyright;®=registered;™=trade_mark;#⃣=hash;*⃣=asterisk;0⃣=zero;1⃣=one;2⃣=two
3⃣=three;4⃣=four;5⃣=five;6⃣=six;7⃣=seven;8⃣=eight;9⃣=nine;🔟=keycap_ten
🔠=capital_abcd;🔡=abcd;🔢=1234;🔣=symbols;🔤=abc;🅰=a;🆎=ab;🅱=b
🆑=cl;🆒=cool;🆓=free;ℹ=information_source;🆔=id;Ⓜ=circled_m;🆕=new;🆖=ng
🅾=o2;🆗=ok;🅿=parking;🆘=sos;🆙=up;🆚=vs;🈁=koko;🈂=sa
🈷=u6708;🈶=u6709;🈯=u6307;🉐=ideograph_advantage;🈹=u5272;🈚=u7121;🈲=u7981;🉑=accept
🈸=u7533;🈴=u5408;🈳=u7a7a;㊗=congratulations;㊙=secret;🈺=u55b6;🈵=u6e80;🔴=red_circle
🟠=orange_circle;🟡=yellow_circle;🟢=green_circle;🔵=blue_circle;🟣=purple_circle;🟤=brown_circle;⚫=black_circle;⚪=white_circle
🟥=red_square;🟧=orange_square;🟨=yellow_square;🟩=green_square;🟦=blue_square;🟪=purple_square;🟫=brown_square;⬛=black_large_square
⬜=white_large_square;◼=black_medium_square;◻=white_medium_square;◾=black_medium_small_square;◽=white_medium_small_square;▪=black_small_square;▫=white_small_square;🔶=large_orange_diamond
🔷=large_blue_diamond;🔸=small_orange_diamond;🔹=small_blue_diamond;🔺=small_red_triangle;🔻=small_red_triangle_down;💠=diamond_shape_with_a_dot_inside;🔘=radio_button;🔳=white_square_button
🔲=black_square_button;🏁=checkered_flag;🚩=triangular_flag_on_post;🎌=crossed_flags;🏴=flag_black;🏳=flag_white;🏳‍🌈=rainbow_flag;🏳‍⚧=transgender_flag
🏴‍☠=pirate_flag;🇦🇨=flag_ac;🇦🇩=flag_ad;🇦🇪=flag_ae;🇦🇫=flag_af;🇦🇬=flag_ag;🇦🇮=flag_ai;🇦🇱=flag_al
🇦🇲=flag_am;🇦🇴=flag_ao;🇦🇶=flag_aq;🇦🇷=flag_ar;🇦🇸=flag_as;🇦🇹=flag_at;🇦🇺=flag_au;🇦🇼=flag_aw
🇦🇽=flag_ax;🇦🇿=flag_az;🇧🇦=flag_ba;🇧🇧=flag_bb;🇧🇩=flag_bd;🇧🇪=flag_be;🇧🇫=flag_bf;🇧🇬=flag_bg
🇧🇭=flag_bh;🇧🇮=flag_bi;🇧🇯=flag_bj;🇧🇱=flag_bl;🇧🇲=flag_bm;🇧🇳=flag_bn;🇧🇴=flag_bo;🇧🇶=flag_bq
🇧🇷=flag_br;🇧🇸=flag_bs;🇧🇹=flag_bt;🇧🇻=flag_bv;🇧🇼=flag_bw;🇧🇾=flag_by;🇧🇿=flag_bz;🇨🇦=flag_ca
🇨🇨=flag_cc;🇨🇩=flag_cd;🇨🇫=flag_cf;🇨🇬=flag_cg;🇨🇭=flag_ch;🇨🇮=flag_ci;🇨🇰=flag_ck;🇨🇱=flag_cl
🇨🇲=flag_cm;🇨🇳=flag_cn;🇨🇴=flag_co;🇨🇵=flag_cp;🇨🇷=flag_cr;🇨🇺=flag_cu;🇨🇻=flag_cv;🇨🇼=flag_cw
🇨🇽=flag_cx;🇨🇾=flag_cy;🇨🇿=flag_cz;🇩🇪=flag_de;🇩🇬=flag_dg;🇩🇯=flag_dj;🇩🇰=flag_dk;🇩🇲=flag_dm
🇩🇴=flag_do;🇩🇿=flag_dz;🇪🇦=flag_ea;🇪🇨=flag_ec;🇪🇪=flag_ee;🇪🇬=flag_eg;🇪🇭=flag_eh;🇪🇷=flag_er
🇪🇸=flag_es;🇪🇹=flag_et;🇪🇺=flag_eu;🇫🇮=flag_fi;🇫🇯=flag_fj;🇫🇰=flag_fk;🇫🇲=flag_fm;🇫🇴=flag_fo
🇫🇷=flag_fr;🇬🇦=flag_ga;🇬🇧=flag_gb;🇬🇩=flag_gd;🇬🇪=flag_ge;🇬🇫=flag_gf;🇬🇬=flag_gg;🇬🇭=flag_gh
🇬🇮=flag_gi;🇬🇱=flag_gl;🇬🇲=flag_gm;🇬🇳=flag_gn;🇬🇵=flag_gp;🇬🇶=flag_gq;🇬🇷=flag_gr;🇬🇸=flag_gs
🇬🇹=flag_gt;🇬🇺=flag_gu;🇬🇼=flag_gw;🇬🇾=flag_gy;🇭🇰=flag_hk;🇭🇲=flag_hm;🇭🇳=flag_hn;🇭🇷=flag_hr
🇭🇹=flag_ht;🇭🇺=flag_hu;🇮🇨=flag_ic;🇮🇩=flag_id;🇮🇪=flag_ie;🇮🇱=flag_il;🇮🇲=flag_im;🇮🇳=flag_in
🇮🇴=flag_io;🇮🇶=flag_iq;🇮🇷=flag_ir;🇮🇸=flag_is;🇮🇹=flag_it;🇯🇪=flag_je;🇯🇲=flag_jm;🇯🇴=flag_jo
🇯🇵=flag_jp;🇰🇪=flag_ke;🇰🇬=flag_kg;🇰🇭=flag_kh;🇰🇮=flag_ki;🇰🇲=flag_km;🇰🇳=flag_kn;🇰🇵=flag_kp
🇰🇷=flag_kr;🇰🇼=flag_kw;🇰🇾=flag_ky;🇰🇿=flag_kz;🇱🇦=flag_la;🇱🇧=flag_lb;🇱🇨=flag_lc;🇱🇮=flag_li
🇱🇰=flag_lk;🇱🇷=flag_lr;🇱🇸=flag_ls;🇱🇹=flag_lt;🇱🇺=flag_lu;🇱🇻=flag_lv;🇱🇾=flag_ly;🇲🇦=flag_ma
🇲🇨=flag_mc;🇲🇩=flag_md;🇲🇪=flag_me;🇲🇫=flag_mf;🇲🇬=flag_mg;🇲🇭=flag_mh;🇲🇰=flag_mk;🇲🇱=flag_ml
🇲🇲=flag_mm;🇲🇳=flag_mn;🇲🇴=flag_mo;🇲🇵=flag_mp;🇲🇶=flag_mq;🇲🇷=flag_mr;🇲🇸=flag_ms;🇲🇹=flag_mt
🇲🇺=flag_mu;🇲🇻=flag_mv;🇲🇼=flag_mw;🇲🇽=flag_mx;🇲🇾=flag_my;🇲🇿=flag_mz;🇳🇦=flag_na;🇳🇨=flag_nc
🇳🇪=flag_ne;🇳🇫=flag_nf;🇳🇬=flag_ng;🇳🇮=flag_ni;🇳🇱=flag_nl;🇳🇴=flag_no;🇳🇵=flag_np;🇳🇷=flag_nr
🇳🇺=flag_nu;🇳🇿=flag_nz;🇴🇲=flag_om;🇵🇦=flag_pa;🇵🇪=flag_pe;🇵🇫=flag_pf;🇵🇬=flag_pg;🇵🇭=flag_ph
🇵🇰=flag_pk;🇵🇱=flag_pl;🇵🇲=flag_pm;🇵🇳=flag_pn;🇵🇷=flag_pr;🇵🇸=flag_ps;🇵🇹=flag_pt;🇵🇼=flag_pw
🇵🇾=flag_py;🇶🇦=flag_qa;🇷🇪=flag_re;🇷🇴=flag_ro;🇷🇸=flag_rs;🇷🇺=flag_ru;🇷🇼=flag_rw;🇸🇦=flag_sa
🇸🇧=flag_sb;🇸🇨=flag_sc;🇸🇩=flag_sd;🇸🇪=flag_se;🇸🇬=flag_sg;🇸🇭=flag_sh;🇸🇮=flag_si;🇸🇯=flag_sj
🇸🇰=flag_sk;🇸🇱=flag_sl;🇸🇲=flag_sm;🇸🇳=flag_sn;🇸🇴=flag_so;🇸🇷=flag_sr;🇸🇸=flag_ss;🇸🇹=flag_st
🇸🇻=flag_sv;🇸🇽=flag_sx;🇸🇾=flag_sy;🇸🇿=flag_sz;🇹🇦=flag_ta;🇹🇨=flag_tc;🇹🇩=flag_td;🇹🇫=flag_tf
🇹🇬=flag_tg;🇹🇭=flag_th;🇹🇯=flag_tj;🇹🇰=flag_tk;🇹🇱=flag_tl;🇹🇲=flag_tm;🇹🇳=flag_tn;🇹🇴=flag_to
🇹🇷=flag_tr;🇹🇹=flag_tt;🇹🇻=flag_tv;🇹🇼=flag_tw;🇹🇿=flag_tz;🇺🇦=flag_ua;🇺🇬=flag_ug;🇺🇲=flag_um
🇺🇳=united_nations;🇺🇸=flag_us;🇺🇾=flag_uy;🇺🇿=flag_uz;🇻🇦=flag_va;🇻🇨=flag_vc;🇻🇪=flag_ve;🇻🇬=flag_vg
🇻🇮=flag_vi;🇻🇳=flag_vn;🇻🇺=flag_vu;🇼🇫=flag_wf;🇼🇸=flag_ws;🇽🇰=flag_xk;🇾🇪=flag_ye;🇾🇹=flag_yt
🇿🇦=flag_za;🇿🇲=flag_zm;🇿🇼=flag_zw;🏴󠁧󠁢󠁥󠁮󠁧󠁿=england;🏴󠁧󠁢󠁳󠁣󠁴󠁿=scotland;🏴󠁧󠁢󠁷󠁬󠁳󠁿=wales;🐦‍🔥=phoenix;🍋‍🟩=lime
🍄‍🟫=brown_mushroom;🙂‍↔=head_shaking_horizontally;🙂‍↕=head_shaking_vertically;⛓‍💥=broken_chain;🫆=fingerprint;🫩=face_with_bags_under_eyes;🪾=leafless_tree;🫜=root_vegetable
🪉=harp;🪏=shovel;🫟=splatter
"#;

pub fn emoji_aria_label(name: &str) -> String {
    match name {
        "thumbsup" => "Thumbs up".into(),
        "thumbsdown" => "Thumbs down".into(),
        "ok_hand" => "OK hand".into(),
        "rofl" => "Rolling on the floor laughing".into(),
        "tada" => "Party popper".into(),
        "100" => "Hundred points".into(),
        "x" => "Cross mark".into(),
        _ => {
            let spaced = name.replace('_', " ");
            let mut chars = spaced.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => "Emoji".into(),
            }
        }
    }
}

pub fn emoji_cdn_url(id: &str, animated: bool, size: u32) -> String {
    if animated {
        format!("https://cdn.discordapp.com/emojis/{id}.gif?size={size}&quality=lossless")
    } else {
        format!("https://cdn.discordapp.com/emojis/{id}.webp?size={size}&quality=lossless")
    }
}

pub fn emoji_cdn_png_url(id: &str, size: u32) -> String {
    format!("https://cdn.discordapp.com/emojis/{id}.png?size={size}&quality=lossless")
}

pub fn is_custom_emoji_shortcode_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'~'))
}

pub fn lookup_guild_emoji_by_name(s: &AppState, name: &str) -> Option<(String, bool)> {
    if name.is_empty() {
        return None;
    }
    if let Some(ref reply) = s.discord.chat.picker.emojis {
        let active_gid = s.discord.active_guild_id.as_deref();
        if let Some(gid) = active_gid
            && let Some(g) = reply.guilds.iter().find(|g| g.id == gid)
            && let Some(em) = g.emojis.iter().find(|e| e.name == name && !e.id.is_empty())
        {
            return Some((em.id.clone(), em.animated));
        }
        for g in &reply.guilds {
            if let Some(em) = g.emojis.iter().find(|e| e.name == name && !e.id.is_empty()) {
                return Some((em.id.clone(), em.animated));
            }
        }
        for g in &reply.guilds {
            if let Some(em) = g
                .emojis
                .iter()
                .find(|e| e.name.eq_ignore_ascii_case(name) && !e.id.is_empty())
            {
                return Some((em.id.clone(), em.animated));
            }
        }
    }
    if let Some(cid) = s.active_chat_channel_id()
        && let Some(msgs) = s.discord.chat.messages_by_channel.get(&cid)
    {
        for m in msgs.iter().rev().take(60) {
            for r in &m.reactions {
                if let Some(id) = r.emoji.id.as_deref().filter(|id| !id.is_empty())
                    && r.emoji
                        .name
                        .as_deref()
                        .is_some_and(|n| n.eq_ignore_ascii_case(name))
                {
                    return Some((id.to_string(), r.emoji.animated));
                }
            }
            if let Some(found) = find_component_emoji_by_name(&m.components, name) {
                return Some(found);
            }
        }
    }
    None
}

fn find_component_emoji_by_name(
    comps: &[exo_rpc::DiscordAppComponent],
    name: &str,
) -> Option<(String, bool)> {
    for c in comps {
        if let Some(ref em) = c.emoji
            && let Some(id) = em.id.as_deref().filter(|id| !id.is_empty())
            && em
                .name
                .as_deref()
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
        {
            return Some((id.to_string(), em.animated));
        }
        for opt in &c.options {
            if let Some(ref em) = opt.emoji
                && let Some(id) = em.id.as_deref().filter(|id| !id.is_empty())
                && em
                    .name
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
            {
                return Some((id.to_string(), em.animated));
            }
        }
        if let Some(found) = find_component_emoji_by_name(&c.components, name) {
            return Some(found);
        }
        if let Some(ref acc) = c.accessory
            && let Some(found) = find_component_emoji_by_name(std::slice::from_ref(acc), name)
        {
            return Some(found);
        }
    }
    None
}

pub fn emoji_image_status(
    s: &AppState,
    id: &str,
    animated: bool,
    hovered: bool,
    max_dim: f32,
    cdn_size: u32,
    scale: f32,
) -> RemoteImageStatus {
    let want_anim = animated && s.discord_emoji_should_animate(hovered);
    let mut any_loading = false;
    if want_anim {
        match s.remote_image_status(&emoji_cdn_url(id, true, cdn_size), max_dim, scale) {
            RemoteImageStatus::Loaded(img) => return RemoteImageStatus::Loaded(img),
            RemoteImageStatus::Loading => any_loading = true,
            RemoteImageStatus::Failed => {}
        }
    }
    match s.remote_image_status(&emoji_cdn_url(id, false, cdn_size), max_dim, scale) {
        RemoteImageStatus::Loaded(img) => return RemoteImageStatus::Loaded(img),
        RemoteImageStatus::Loading => return RemoteImageStatus::Loading,
        RemoteImageStatus::Failed => {}
    }
    match s.remote_image_status(&emoji_cdn_png_url(id, cdn_size), max_dim, scale) {
        RemoteImageStatus::Loaded(img) => RemoteImageStatus::Loaded(img),
        RemoteImageStatus::Loading => RemoteImageStatus::Loading,
        RemoteImageStatus::Failed => {
            if any_loading {
                RemoteImageStatus::Loading
            } else {
                RemoteImageStatus::Failed
            }
        }
    }
}

pub fn emoji_image_status_tag(
    s: &AppState,
    id: &str,
    animated: bool,
    hovered: bool,
    max_dim: f32,
    cdn_size: u32,
    scale: f32,
) -> u8 {
    match emoji_image_status(s, id, animated, hovered, max_dim, cdn_size, scale) {
        RemoteImageStatus::Loaded(_) => 1,
        RemoteImageStatus::Loading => 2,
        RemoteImageStatus::Failed => 3,
    }
}

pub fn emoji_inline_pixels(
    s: &AppState,
    id: &str,
    animated: bool,
    hovered: bool,
    px: f32,
    scale: f32,
) -> Option<rune::Pixels> {
    let cdn_sz = if px > 28.0 { 96 } else { 48 };
    match emoji_image_status(s, id, animated, hovered, px, cdn_sz, scale) {
        RemoteImageStatus::Loaded(img) => Some(img.pixels().clone()),
        _ => None,
    }
}

pub fn discord_emoji_el(
    s: &AppState,
    emoji: &exo_rpc::DiscordReactionEmoji,
    size: f32,
    hovered: bool,
    scale: f32,
) -> El {
    let resolved = emoji
        .id
        .as_deref()
        .filter(|id| !id.is_empty())
        .map(|id| (id.to_string(), emoji.animated))
        .or_else(|| {
            emoji
                .name
                .as_deref()
                .filter(|n| is_custom_emoji_shortcode_name(n))
                .and_then(|n| lookup_guild_emoji_by_name(s, n))
        });
    if let Some((id, animated)) = resolved {
        match emoji_image_status(s, &id, animated, hovered, size, 48, scale) {
            RemoteImageStatus::Loaded(img) => {
                return el()
                    .size(size, size)
                    .pixels_fit(img.pixels(), SurfaceFit::Fit);
            }
            RemoteImageStatus::Loading => {
                return el().size(size, size).radius(4.0).fill(placeholder_fill());
            }
            RemoteImageStatus::Failed => {
                let fallback = emoji
                    .name
                    .as_deref()
                    .filter(|n| !n.is_empty())
                    .unwrap_or("emoji");
                return text(format!(":{fallback}:"))
                    .font(type_label())
                    .color(fg_secondary());
            }
        }
    }
    if let Some(name) = emoji.name.as_deref().filter(|n| !n.is_empty()) {
        if is_custom_emoji_shortcode_name(name) {
            return text(format!(":{name}:"))
                .font(type_label())
                .color(fg_secondary());
        }
        if let Some(ri) = parse_regional_indicator(name) {
            return match ri {
                RegionalIndicatorKind::Single(letter) => el()
                    .key(format!("dc-ri-{letter}"))
                    .size(size, size)
                    .radius((size * 0.22).round().max(3.0))
                    .fill(exo_kit::control_fill())
                    .center()
                    .child(
                        text(letter.to_string())
                            .font(TextStyle::new((size * 0.66).round().max(12.0), 700.0))
                            .color(Color::WHITE),
                    ),
                RegionalIndicatorKind::FlagPair(a, b) => {
                    let badge_w = (size * 1.28).round().max(size + 4.0);
                    el().key(format!("dc-flag-{a}{b}"))
                        .size(badge_w, size)
                        .radius((size * 0.22).round().max(3.0))
                        .fill(exo_kit::control_fill_raised())
                        .center()
                        .child(
                            text(format!("{a}{b}"))
                                .font(TextStyle::new((size * 0.50).round().max(12.0), 700.0))
                                .color(Color::WHITE),
                        )
                }
            };
        }
        return el().size(size, size).center().child(
            text(name.to_string())
                .font(TextStyle::new((size * 0.88).round().max(13.0), 400.0))
                .color(FG),
        );
    }
    text(":emoji:").font(type_label()).color(fg_secondary())
}

pub fn reaction_emoji_el(s: &AppState, emoji: &exo_rpc::DiscordReactionEmoji, scale: f32) -> El {
    reaction_emoji_el_with_hover(s, emoji, false, scale)
}

pub fn reaction_emoji_el_with_hover(
    s: &AppState,
    emoji: &exo_rpc::DiscordReactionEmoji,
    hovered: bool,
    scale: f32,
) -> El {
    discord_emoji_el(s, emoji, 18.0, hovered, scale)
}

pub fn sticker_cdn_url_for_motion(
    id: &str,
    format: i32,
    size: u32,
    animated: bool,
) -> Option<String> {
    match format {
        3 => None,
        4 => {
            if animated {
                Some(format!(
                    "https://media.discordapp.net/stickers/{id}.gif?size={size}"
                ))
            } else {
                Some(format!(
                    "https://media.discordapp.net/stickers/{id}.gif?size={size}&format=webp"
                ))
            }
        }
        2 => {
            if animated {
                Some(format!(
                    "https://media.discordapp.net/stickers/{id}.png?size={size}"
                ))
            } else {
                Some(format!(
                    "https://media.discordapp.net/stickers/{id}.png?size={size}&passthrough=false"
                ))
            }
        }
        _ => Some(format!(
            "https://media.discordapp.net/stickers/{id}.png?size={size}"
        )),
    }
}

fn gif_preview_url(g: &DiscordGif) -> Option<String> {
    let media = exo_rpc::remote_art::classify_picker_gif(
        &g.src,
        g.preview.as_deref(),
        g.gif_src.as_deref(),
        2,
    );
    media.poster_url.or(media.hover_gif_url)
}

pub(crate) fn show_gif_picker_tab(s: &AppState) -> bool {
    if s.status == HostStatus::Connected {
        return true;
    }
    let picker = &s.discord.chat.picker;
    picker.gifs.iter().any(|g| gif_preview_url(g).is_some())
        || picker
            .gif_favorites
            .iter()
            .any(|g| !g.src.trim().is_empty())
}

pub(crate) fn show_sticker_picker_tab(s: &AppState) -> bool {
    if s.status == HostStatus::Connected {
        return true;
    }
    let picker = &s.discord.chat.picker;
    picker.stickers.iter().any(|g| {
        g.stickers.iter().any(|st| {
            st.format != 3
                || picker
                    .sticker_lottie_json
                    .get(&st.id)
                    .is_some_and(Option::is_some)
        })
    })
}

fn tab_pill(key: &str, label: &str, active: bool) -> Chip {
    Chip::new(key, label, active)
}

fn close_expression_picker(s: &mut AppState) {
    s.discord.chat.picker.open_for_composer = false;
    s.discord.chat.picker.open_for_reaction = None;
    s.discord.chat.picker.hovered_gif_key = None;
    s.discord.chat.picker.hovered_sticker_id = None;
    s.discord.chat.picker.gifs_search_due_at = None;
    s.discord.chat.emoji_picker_for = None;
    s.discord.chat.composer_emoji_open = false;
    s.clear_picker_gif_player();
}

fn picker_search_field(s: &AppState, tab: ExpressionTab, placeholder: &str) -> El {
    row()
        .key("dc-exp-search-field")
        .w(PICKER_SEARCH_W)
        .h(PICKER_SEARCH_H)
        .child(
            exo_kit::search_field("dc-exp-search", &s.discord.chat.picker.query, placeholder)
                .placeholder(placeholder)
                .clear_key("dc-exp-search-clear")
                .width(PICKER_SEARCH_W)
                .height(PICKER_SEARCH_H)
                .autofocus()
                .on_submit(move |s: &mut AppState| {
                    if tab == ExpressionTab::Gif {
                        let q = s.discord.chat.picker.query.text.trim().to_string();
                        s.search_discord_gifs(if q.is_empty() { None } else { Some(&q) });
                    }
                })
                .on_edit(move |s: &mut AppState| {
                    if tab == ExpressionTab::Gif {
                        s.schedule_gif_search();
                    }
                    &mut s.discord.chat.picker.query
                }),
        )
}

pub fn expression_picker_popover(s: &AppState, scale: f32) -> Option<El> {
    let for_composer = s.discord.chat.picker.open_for_composer;
    let for_reaction = s.discord.chat.picker.open_for_reaction.clone();
    if !for_composer && for_reaction.is_none() {
        return None;
    }

    let show_gif = for_composer && show_gif_picker_tab(s);
    let show_sticker = for_composer && show_sticker_picker_tab(s);
    let tab = if for_reaction.is_some() {
        ExpressionTab::Emoji
    } else {
        match s.discord.chat.picker.tab {
            ExpressionTab::Gif if !show_gif => ExpressionTab::Emoji,
            ExpressionTab::Sticker if !show_sticker => ExpressionTab::Emoji,
            other => other,
        }
    };

    let (avail_w, avail_h) = dc_window_bounds(s);
    let picker_w = scaled(498.0).min(avail_w);
    let fixed_h =
        2.0 * PICKER_PAD + PICKER_TAB_H + 3.0 * PICKER_GAP + PICKER_SEARCH_H + PICKER_FOOTER_H;
    let grid_h = (((scaled(486.0) - fixed_h) / EMOJI_CELL).floor() * EMOJI_CELL).max(EMOJI_CELL);
    let picker_h = (fixed_h + grid_h).min((avail_h - 64.0).max(260.0));
    let body_h = (picker_h - fixed_h).max(EMOJI_CELL);
    let inner_w = (picker_w - 32.0).max(200.0);

    let dialog_label = if for_reaction.is_some() {
        "Add reaction"
    } else {
        "Expression picker"
    };

    let mut box_el = material(
        col()
            .key("dc-expr-picker")
            .role("dialog")
            .label(dialog_label)
            .w(picker_w)
            .h(picker_h)
            .padding(PICKER_PAD)
            .gap(PICKER_GAP)
            .hit(),
        Material::Smoke,
        Ground::Void,
    )
    .pin(
        None,
        None,
        Some(crate::discord_chat::CHAT_PAD_R + PICKER_INSET_R),
        Some(crate::discord_chat::picker_bottom(s)),
    )
    .continuous_corners()
    .hit()
    .cursor(Cursor::Default)
    .transition(picker_pop_transition())
    .raise()
    .modal(true, close_expression_picker)
    .modal_live(["top-bar", "dc-composer-emoji"]);

    if for_composer {
        let selected = match tab {
            ExpressionTab::Gif => "gif",
            ExpressionTab::Sticker => "sticker",
            ExpressionTab::Emoji => "emoji",
        };
        let mut tabs = exo_kit::Tabs::new(
            "dc-exp",
            "Expressions",
            selected,
            |s: &mut AppState, value: &str, _| {
                s.switch_expression_tab(match value {
                    "gif" => ExpressionTab::Gif,
                    "sticker" => ExpressionTab::Sticker,
                    _ => ExpressionTab::Emoji,
                })
            },
        )
        .height(PICKER_TAB_H)
        .hairline(false);
        if show_gif {
            tabs = tabs.tab("gif", "GIFs");
        }
        if show_sticker {
            tabs = tabs.tab("sticker", "Stickers");
        }
        tabs = tabs.tab("emoji", "Emoji");
        box_el = box_el.child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(tabs.build())
                .child(
                    IconBtn::plain(
                        "dc-exp-close",
                        "Close picker",
                        icon_close(16.0, fg_secondary()),
                    )
                    .compact()
                    .on_press(close_expression_picker),
                ),
        );
    } else {
        box_el = box_el.child(
            row()
                .w_full()
                .justify_between()
                .center_y()
                .child(text("Add reaction").font(type_section()).color(FG))
                .child(
                    IconBtn::plain(
                        "dc-exp-close",
                        "Close picker",
                        icon_close(16.0, fg_secondary()),
                    )
                    .compact()
                    .on_press(close_expression_picker),
                ),
        );
    }

    let search_placeholder = match tab {
        ExpressionTab::Emoji => "Search emoji",
        ExpressionTab::Gif => "Search GIFs",
        ExpressionTab::Sticker => "Search stickers",
    };

    box_el = box_el.child(picker_search_field(s, tab, search_placeholder));

    match tab {
        ExpressionTab::Emoji => {
            box_el = box_el.child(emoji_tab_body(
                s,
                for_reaction.as_deref(),
                inner_w,
                body_h,
                scale,
            ));
            box_el = box_el.child(emoji_footer_bar(s, scale));
        }
        ExpressionTab::Gif => {
            box_el = box_el.child(gif_tab_body(s, scale));
        }
        ExpressionTab::Sticker => {
            box_el = box_el.child(sticker_tab_body(s, inner_w, scale));
        }
    }

    Some(box_el)
}

#[derive(Clone)]
struct CustomEmojiRowItem {
    id: String,
    name: String,
    animated: bool,
    native: bool,
}

#[derive(Clone)]
enum EmojiVirtualRow {
    Header {
        key: String,
        title: String,
    },
    Unicode {
        key: String,
        section: &'static str,
        items: Vec<(&'static str, &'static str)>,
    },
    Custom {
        key: String,
        section: &'static str,
        items: Vec<CustomEmojiRowItem>,
    },
}

impl EmojiVirtualRow {
    fn key(&self) -> &str {
        match self {
            Self::Header { key, .. } | Self::Unicode { key, .. } | Self::Custom { key, .. } => key,
        }
    }
}

fn find_custom_emoji_by_id(s: &AppState, id: &str) -> Option<CustomEmojiRowItem> {
    let data = s.discord.chat.picker.emojis.as_ref()?;
    for guild in &data.guilds {
        for em in &guild.emojis {
            if em.id == id {
                return Some(CustomEmojiRowItem {
                    id: em.id.clone(),
                    name: em.name.clone(),
                    animated: em.animated,
                    native: em.native,
                });
            }
        }
    }
    None
}

fn resolve_preview_emoji(
    s: &AppState,
) -> (String, String, Option<&'static str>, Option<(String, bool)>) {
    if let Some(ref hovered) = s.discord.chat.picker.hovered_name {
        if let Some(ch) = unicode_char_by_name(hovered) {
            return (hovered.clone(), hovered.clone(), Some(ch), None);
        }
        if let Some(em) = find_custom_emoji_by_id(s, hovered) {
            return (em.id.clone(), em.name, None, Some((em.id, em.animated)));
        }
        return (hovered.clone(), hovered.clone(), None, None);
    }
    if let Some(first_fav) = s.discord.chat.picker.emoji_favorites.first() {
        if let Some(ch) = unicode_char_by_name(first_fav) {
            return (first_fav.clone(), first_fav.clone(), Some(ch), None);
        }
        if let Some(em) = find_custom_emoji_by_id(s, first_fav) {
            return (em.id.clone(), em.name, None, Some((em.id, em.animated)));
        }
    }
    ("grinning".into(), "grinning".into(), Some("😀"), None)
}

fn emoji_footer_bar(s: &AppState, scale: f32) -> El {
    let (fav_key, display_name, glyph, custom_preview) = resolve_preview_emoji(s);
    let is_fav = s
        .discord
        .chat
        .picker
        .emoji_favorites
        .iter()
        .any(|k| k == &fav_key);
    let star_label = if is_fav {
        format!("Remove {} from favorites", emoji_aria_label(&display_name))
    } else {
        format!("Favorite {}", emoji_aria_label(&display_name))
    };

    let mut left = row().grow(1.0).min_w(0.0).gap(6.0).center_y();
    if let Some(ch) = glyph {
        left = left.child(text(ch).font(type_body()).color(FG));
    } else if let Some((cid, animated)) = custom_preview {
        let animate = animated && s.discord_emoji_should_animate(false);
        let img = if animate {
            s.remote_image_sized(&emoji_cdn_url(&cid, true, 48), 22.0, scale)
                .or_else(|| s.remote_image_sized(&emoji_cdn_url(&cid, false, 48), 22.0, scale))
        } else {
            s.remote_image_sized(&emoji_cdn_url(&cid, false, 48), 22.0, scale)
        };
        if let Some(img) = img {
            left = left.child(
                el().size(20.0, 20.0)
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            );
        }
    }
    left = left.child(
        text(format!(":{display_name}:"))
            .font(type_detail())
            .color(FG)
            .truncate(),
    );

    row()
        .key("dc-exp-footer")
        .w_full()
        .h(30.0)
        .px(4.0)
        .gap(8.0)
        .justify_between()
        .center_y()
        .child(left)
        .child(
            IconBtn::plain(
                "dc-exp-fav-toggle",
                star_label,
                if is_fav {
                    icon_star_filled(16.0, FG)
                } else {
                    icon_star(16.0, FG)
                },
            )
            .compact()
            .checked(is_fav)
            .on_press(move |s: &mut AppState| s.toggle_emoji_favorite(&fav_key)),
        )
}

fn frequent_keys(s: &AppState, reacting: bool) -> Vec<String> {
    let list = if reacting {
        &s.discord.chat.picker.emoji_reactions
    } else {
        &s.discord.chat.picker.emoji_frequent
    };
    list.iter().take(42).cloned().collect()
}

fn emoji_rows_for_keys(
    s: &AppState,
    keys: &[String],
    rows: &mut Vec<EmojiVirtualRow>,
    key_tag: &str,
    section: &'static str,
) {
    let mut uni = Vec::new();
    let mut custom = Vec::new();
    for key in keys {
        if let Some(ch) = unicode_char_by_name(key) {
            let bare = |s: &str| s.replace('\u{FE0F}', "");
            let wanted = bare(ch);
            let name = UNICODE_EMOJI_GROUPS
                .iter()
                .flat_map(|(_, list)| list.iter())
                .find(|&&(_, c)| bare(c) == wanted)
                .map(|&(n, _)| n)
                .unwrap_or(NEW_EMOJI_FALLBACK);
            uni.push((name, ch));
        } else if let Some(em) = find_custom_emoji_by_id(s, key) {
            custom.push(em);
        }
    }
    for (ci, chunk) in uni.chunks(4).enumerate() {
        rows.push(EmojiVirtualRow::Unicode {
            key: format!("dc-erow-{key_tag}-u-{ci}"),
            section,
            items: chunk.to_vec(),
        });
    }
    for (ci, chunk) in custom.chunks(4).enumerate() {
        rows.push(EmojiVirtualRow::Custom {
            key: format!("dc-erow-{key_tag}-c-{ci}"),
            section,
            items: chunk.to_vec(),
        });
    }
}

fn build_emoji_virtual_rows(s: &AppState, cols: usize, reacting: bool) -> Vec<EmojiVirtualRow> {
    let q = s.discord.chat.picker.query.text.trim().to_lowercase();
    let rail = s.discord.chat.picker.emoji_rail.clone();
    let mut rows = Vec::new();
    let show = |want: &str| rail.as_deref().is_none_or(|r| r == want);

    if q.is_empty() && show("frequent") {
        let keys = frequent_keys(s, reacting);
        let mut frequent = Vec::new();
        emoji_rows_for_keys(s, &keys, &mut frequent, "freq", "freq");
        if !frequent.is_empty() {
            rows.push(EmojiVirtualRow::Header {
                key: "dc-erow-hdr-freq".into(),
                title: "Frequently used".into(),
            });
            let _ = cols;
            rows.extend(frequent);
        }
    }

    if q.is_empty() && show("favorites") && !s.discord.chat.picker.emoji_favorites.is_empty() {
        let keys = s.discord.chat.picker.emoji_favorites.clone();
        let mut fav = Vec::new();
        emoji_rows_for_keys(s, &keys, &mut fav, "fav", "fav");
        if !fav.is_empty() {
            rows.push(EmojiVirtualRow::Header {
                key: "dc-erow-hdr-fav".into(),
                title: "Favorites".into(),
            });
            rows.extend(fav);
        }
    }

    if let Some(ref data) = s.discord.chat.picker.emojis {
        for (gi, guild) in data.guilds.iter().enumerate() {
            if !show(&format!("g-{gi}")) {
                continue;
            }
            let matching: Vec<CustomEmojiRowItem> = guild
                .emojis
                .iter()
                .filter(|e| q.is_empty() || e.name.to_lowercase().contains(&q))
                .map(|em| CustomEmojiRowItem {
                    id: em.id.clone(),
                    name: em.name.clone(),
                    animated: em.animated,
                    native: em.native,
                })
                .collect();
            if matching.is_empty() {
                continue;
            }
            rows.push(EmojiVirtualRow::Header {
                key: format!("dc-erow-hdr-g-{gi}-{}", guild.id),
                title: if gi == 0 {
                    format!("Top emoji in {}", guild.name)
                } else {
                    guild.name.clone()
                },
            });
            for (ci, chunk) in matching.chunks(cols).enumerate() {
                rows.push(EmojiVirtualRow::Custom {
                    key: format!("dc-erow-g-{gi}-{ci}"),
                    section: "custom",
                    items: chunk.to_vec(),
                });
            }
        }
    }

    for (gi, (group_name, emojis)) in UNICODE_EMOJI_GROUPS.iter().enumerate() {
        if !show(&format!("o-{gi}")) {
            continue;
        }
        let matching: Vec<(&'static str, &'static str)> = emojis
            .iter()
            .copied()
            .filter(|(name, ch)| q.is_empty() || name.contains(&q) || ch.contains(&q))
            .collect();
        if matching.is_empty() {
            continue;
        }
        rows.push(EmojiVirtualRow::Header {
            key: format!("dc-erow-hdr-u-{gi}"),
            title: (*group_name).to_string(),
        });
        for (ci, chunk) in matching.chunks(cols).enumerate() {
            rows.push(EmojiVirtualRow::Unicode {
                key: format!("dc-erow-u-{gi}-{ci}"),
                section: "uni",
                items: chunk.to_vec(),
            });
        }
    }

    rows
}

fn render_emoji_virtual_row(
    s: &AppState,
    entry: &EmojiVirtualRow,
    reacting_msg_id: Option<&str>,
    active_cid: &str,
    scale: f32,
) -> El {
    match entry {
        EmojiVirtualRow::Header { key, title } => row()
            .key(key.clone())
            .w_full()
            .h(EMOJI_CELL)
            .items_end()
            .pb(8.0)
            .child(text(title.clone()).font(type_label()).color(fg_secondary())),
        EmojiVirtualRow::Unicode {
            key,
            section,
            items,
        } => {
            let mut r = row().key(key.clone()).w_full().h(EMOJI_CELL);
            for &(name, ch) in items {
                let is_fav = s
                    .discord
                    .chat
                    .picker
                    .emoji_favorites
                    .iter()
                    .any(|k| k == name);
                r = r.child(unicode_emoji_tile(
                    name,
                    ch,
                    reacting_msg_id,
                    active_cid,
                    section,
                    is_fav,
                ));
            }
            r
        }
        EmojiVirtualRow::Custom {
            key,
            section,
            items,
        } => {
            let mut r = row().key(key.clone()).w_full().h(EMOJI_CELL);
            for em in items {
                let is_fav = s
                    .discord
                    .chat
                    .picker
                    .emoji_favorites
                    .iter()
                    .any(|k| k == &em.id);
                r = r.child(custom_emoji_tile(
                    s,
                    em,
                    reacting_msg_id,
                    active_cid,
                    section,
                    is_fav,
                    scale,
                ));
            }
            r
        }
    }
}

fn custom_emoji_tile(
    s: &AppState,
    em: &CustomEmojiRowItem,
    reacting_msg_id: Option<&str>,
    active_cid: &str,
    section: &'static str,
    is_fav: bool,
    scale: f32,
) -> El {
    let locked = !em.native;
    let is_hovered = s.discord.chat.picker.hovered_name.as_deref() == Some(em.id.as_str());
    let em_key = em.id.clone();
    let em_name = em.name.clone();
    let em_text = format!(
        "<{}:{}:{}>",
        if em.animated { "a" } else { "" },
        em.name,
        em.id
    );
    let reaction_key = format!("{}:{}", em.name, em.id);
    let reacting = reacting_msg_id.map(str::to_string);
    let cid_c = active_cid.to_string();
    let prefix = section;

    let mut btn = el()
        .key(format!("dc-cem-{prefix}-{}", em.id))
        .size(EMOJI_CELL, EMOJI_CELL)
        .radius(8.0)
        .role("button")
        .label(emoji_aria_label(&em_name))
        .disabled(locked)
        .focusable(!locked)
        .opacity(if locked { DISABLED_ALPHA } else { 1.0 })
        .cursor(if locked {
            Cursor::NotAllowed
        } else {
            Cursor::Pointer
        })
        .center()
        .hit()
        .motion(MOTION_OUT);

    match emoji_image_status(s, &em.id, em.animated, is_hovered, EMOJI_GLYPH, 96, scale) {
        RemoteImageStatus::Loaded(img) => {
            btn = btn.child(
                el().size(EMOJI_GLYPH, EMOJI_GLYPH)
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            );
        }
        RemoteImageStatus::Loading => {
            btn = btn.child(el().size(24.0, 24.0).radius(6.0).fill(placeholder_fill()));
        }
        RemoteImageStatus::Failed => {
            btn = btn.child(
                text(format!(":{}:", em.name))
                    .font(type_label())
                    .color(fg_secondary())
                    .w_full()
                    .truncate(),
            );
        }
    }

    if !locked {
        let fav_k = em_key.clone();
        let key_fav = em_key.clone();
        let hover_k = em_key.clone();
        btn = btn
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .dc_focus(8.0)
            .on_hover_change(move |s: &mut AppState, on, _| {
                if on {
                    s.discord.chat.picker.hovered_name = Some(hover_k.clone());
                } else if s.discord.chat.picker.hovered_name.as_deref() == Some(hover_k.as_str()) {
                    s.discord.chat.picker.hovered_name = None;
                }
            })
            .on_key(move |s: &mut AppState, ev, _| {
                if matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("f") || t == "*") {
                    s.toggle_emoji_favorite(&key_fav);
                    true
                } else {
                    false
                }
            })
            .on_press(move |s: &mut AppState| {
                s.note_emoji_use(&em_key, reacting.is_some());
                if let Some(ref mid) = reacting {
                    s.toggle_discord_reaction(&cid_c, mid, &reaction_key, false);
                } else {
                    s.discord.chat.composer.text.push_str(&em_text);
                    let end = s.discord.chat.composer.text.len();
                    s.discord.chat.composer.anchor = end;
                    s.discord.chat.composer.focus = end;
                    close_expression_picker(s);
                }
                s.discord.chat.picker.hovered_name = Some(em_key.clone());
            })
            .on_secondary_press(move |s: &mut AppState, _, _| {
                s.toggle_emoji_favorite(&fav_k);
            });
        if is_fav {
            btn = btn.child(
                el().pin(None, Some(2.0), Some(2.0), None)
                    .size(5.0, 5.0)
                    .radius(2.5)
                    .fill(good()),
            );
        }
    } else {
        btn = btn.child(
            text(format!(":{}", em.name.chars().take(3).collect::<String>()))
                .font(type_label())
                .color(fg_secondary()),
        );
    }

    btn
}

const EMOJI_RAIL_W: f32 = 48.0;

fn rail_button(id: &str, glyph: El, label: &str, active: bool) -> El {
    let target = id.to_string();
    row()
        .key(format!("dc-exp-rail-{id}"))
        .role("button")
        .label(label.to_string())
        .checked(active)
        .focusable(true)
        .dc_focus(8.0)
        .size(36.0, 36.0)
        .radius(8.0)
        .fill(if active {
            placeholder_fill()
        } else {
            rune::Color::TRANSPARENT
        })
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .center()
        .hit()
        .cursor(Cursor::Pointer)
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .on_press(move |s: &mut AppState| {
            let current = s.discord.chat.picker.emoji_rail.clone();
            s.discord.chat.picker.emoji_rail = if current.as_deref() == Some(target.as_str()) {
                None
            } else {
                Some(target.clone())
            };
        })
        .child(glyph)
}

fn emoji_rail(s: &AppState, scale: f32) -> El {
    let mut rail = col().w(EMOJI_RAIL_W).gap(4.0).items_center();
    let selected = s.discord.chat.picker.emoji_rail.clone();
    rail = rail.child(rail_button(
        "frequent",
        icon_clock(18.0, fg_secondary()),
        "Frequently used",
        selected.as_deref() == Some("frequent"),
    ));
    rail = rail.child(rail_button(
        "favorites",
        icon_star(18.0, fg_secondary()),
        "Favorites",
        selected.as_deref() == Some("favorites"),
    ));
    if let Some(ref data) = s.discord.chat.picker.emojis {
        for (gi, guild) in data.guilds.iter().enumerate() {
            if guild.emojis.is_empty() {
                continue;
            }
            let id = format!("g-{gi}");
            rail = rail.child(rail_button(
                &id,
                avatar_box(
                    s,
                    guild.icon.as_deref(),
                    &guild.name,
                    24.0,
                    7.0,
                    None,
                    false,
                    scale,
                ),
                &guild.name,
                selected.as_deref() == Some(id.as_str()),
            ));
        }
    }
    for (gi, (group_name, emojis)) in UNICODE_EMOJI_GROUPS.iter().enumerate() {
        let id = format!("o-{gi}");
        let glyph_char = emojis.first().map(|&(_, ch)| ch).unwrap_or("😀");
        rail = rail.child(rail_button(
            &id,
            text(glyph_char.to_string())
                .font(TextStyle::new(16.0, 400.0))
                .color(FG),
            group_name,
            selected.as_deref() == Some(id.as_str()),
        ));
    }
    col()
        .key("dc-exp-rail")
        .w(EMOJI_RAIL_W)
        .min_h(0.0)
        .gap(4.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(compact_scroll_fade())
        .child(rail)
}

fn emoji_tab_body(
    s: &AppState,
    reacting_msg_id: Option<&str>,
    inner_w: f32,
    body_h: f32,
    scale: f32,
) -> El {
    let grid_w = inner_w - EMOJI_RAIL_W - 8.0;
    let cols = (grid_w / EMOJI_CELL).floor().clamp(4.0, 12.0) as usize;
    let reacting = reacting_msg_id.is_some();
    let rows = Rc::new(build_emoji_virtual_rows(s, cols, reacting));
    let whole_h = ((body_h / EMOJI_CELL).floor() * EMOJI_CELL).max(EMOJI_CELL);

    if rows.is_empty() {
        return row()
            .key("dc-exp-scroll")
            .grow(1.0)
            .w_full()
            .min_h(0.0)
            .child(emoji_rail(s, scale))
            .child(
                el().grow(1.0).min_h(0.0).py(24.0).center().child(
                    text("No emoji match.")
                        .font(type_detail())
                        .color(fg_secondary()),
                ),
            );
    }

    let count = rows.len();
    let rows_for_keys = Rc::clone(&rows);
    let rows_for_build = Rc::clone(&rows);
    let reacting_owned = reacting_msg_id.map(str::to_string);
    let active_cid = s.active_chat_channel_id().unwrap_or_default();

    row()
        .key("dc-exp-scroll")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .child(emoji_rail(s, scale))
        .child(
            col()
                .key("dc-exp-grid")
                .grow(1.0)
                .min_w(0.0)
                .min_h(0.0)
                .h(whole_h)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(dc_scroll_fade())
                .child(
                    col()
                        .key("dc-exp-emoji-rows")
                        .w_full()
                        .growth(GrowthSpec::default())
                        .virtual_rows(
                            count,
                            EMOJI_CELL,
                            move |_: &AppState, i| Cow::Owned(rows_for_keys[i].key().to_string()),
                            move |s: &AppState, i| {
                                render_emoji_virtual_row(
                                    s,
                                    &rows_for_build[i],
                                    reacting_owned.as_deref(),
                                    &active_cid,
                                    scale,
                                )
                            },
                        ),
                ),
        )
}

fn unicode_emoji_tile(
    name: &str,
    ch: &str,
    reacting_msg_id: Option<&str>,
    active_cid: &str,
    section: &'static str,
    is_fav: bool,
) -> El {
    let key_prefix = section;
    let name_s = name.to_string();
    let hover_s = name.to_string();
    let ch_s = ch.to_string();
    let fav_key = name.to_string();
    let key_fav = name.to_string();
    let reacting = reacting_msg_id.map(str::to_string);
    let cid_c = active_cid.to_string();
    let mut tile = el()
        .key(format!("dc-uem-{key_prefix}-{name}"))
        .role("button")
        .label(emoji_aria_label(name))
        .focusable(true)
        .dc_focus(8.0)
        .size(EMOJI_CELL, EMOJI_CELL)
        .radius(8.0)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .cursor(Cursor::Pointer)
        .center()
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .on_hover(move |s: &mut AppState| {
            s.discord.chat.picker.hovered_name = Some(hover_s.clone());
        })
        .on_key(move |s: &mut AppState, ev, _| {
            if matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("f") || t == "*") {
                s.toggle_emoji_favorite(&key_fav);
                true
            } else {
                false
            }
        })
        .on_press(move |s: &mut AppState| {
            s.note_emoji_use(&name_s, reacting.is_some());
            if let Some(ref mid) = reacting {
                s.toggle_discord_reaction(&cid_c, mid, &ch_s, false);
            } else {
                s.discord.chat.composer.text.push_str(&ch_s);
                let end = s.discord.chat.composer.text.len();
                s.discord.chat.composer.anchor = end;
                s.discord.chat.composer.focus = end;
                close_expression_picker(s);
            }
            s.discord.chat.picker.hovered_name = Some(name_s.clone());
        })
        .on_secondary_press(move |s: &mut AppState, _, _| {
            s.toggle_emoji_favorite(&fav_key);
        })
        .child(text(ch).font(TextStyle::new(EMOJI_GLYPH, 400.0)).color(FG));
    if is_fav {
        tile = tile.child(
            el().pin(None, Some(2.0), Some(2.0), None)
                .size(5.0, 5.0)
                .radius(2.5)
                .fill(FG),
        );
    }
    tile
}

#[derive(Clone)]
struct GifRowItem {
    idx: usize,
    key: String,
    url: String,
    raw_src: String,
    poster: Option<String>,
    hover_video: Option<String>,
    hover_gif: Option<String>,
    title: String,
    width: u32,
    height: u32,
}

fn render_gif_card(s: &AppState, item: &GifRowItem, starred: bool, scale: f32) -> El {
    let url_pick = item.url.clone();
    let url_star = item.url.clone();
    let src_star = item.raw_src.clone();
    let gw = item.width;
    let gh = item.height;
    let hovered = s.discord.chat.picker.hovered_gif_key.as_deref() == Some(item.key.as_str());
    let can_animate = hovered && s.chrome.window_focused && !s.discord_reduce_motion();

    let poster_status = item
        .poster
        .as_deref()
        .map(|u| s.remote_image_status(u, 190.0, scale));
    let poster_img = match &poster_status {
        Some(RemoteImageStatus::Loaded(img)) => Some(img.clone()),
        _ => None,
    };
    let poster_failed = matches!(poster_status, Some(RemoteImageStatus::Failed));

    let hover_key = item.key.clone();
    let mut card_btn = el()
        .key(format!("dc-gif-{}", item.idx))
        .role("button")
        .label(item.title.clone())
        .focusable(true)
        .dc_focus(RADIUS_SMALL)
        .w_full()
        .h(124.0)
        .radius(RADIUS_SMALL)
        .clip_rounded(RADIUS_SMALL)
        .fill(placeholder_fill())
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .cursor(Cursor::Pointer)
        .hit()
        .press_on_down()
        .press_scale(ROW_PRESS_SCALE)
        .on_hover_change(move |s: &mut AppState, on, _| {
            if on {
                s.discord.chat.picker.hovered_gif_key = Some(hover_key.clone());
            } else if s.discord.chat.picker.hovered_gif_key.as_deref() == Some(hover_key.as_str()) {
                s.discord.chat.picker.hovered_gif_key = None;
                s.clear_picker_gif_player();
            }
        })
        .on_press(move |s: &mut AppState| s.send_direct_gif(&url_pick));

    let mut rendered_media = false;
    if can_animate {
        if let Some(ref vurl) = item.hover_video
            && let Some(player) = s.acquire_picker_gif_player(&item.key, vurl)
            && !matches!(player.state(), PlayerState::Failed(_))
        {
            let mut vid = el().w_full().h_full().video(&player, SurfaceFit::Fill);
            if let Some(ref pimg) = poster_img {
                vid = vid.video_poster(pimg.pixels().clone());
            }
            card_btn = card_btn.child(vid);
            rendered_media = true;
        }
        if !rendered_media
            && let Some(ref gurl) = item.hover_gif
            && let Some(img) = s.remote_image_sized(gurl, 190.0, scale)
        {
            card_btn = card_btn.pixels_fit(img.pixels(), SurfaceFit::Fill);
            rendered_media = true;
        }
    }
    if !rendered_media {
        if let Some(ref pimg) = poster_img {
            card_btn = card_btn.pixels_fit(pimg.pixels(), SurfaceFit::Fill);
            rendered_media = true;
        } else if let Some(ref gurl) = item.hover_gif
            && item.poster.is_none()
            && let Some(img) = s.remote_image_sized(gurl, 190.0, scale)
        {
            let still = s.static_frame_pixels(&img);
            card_btn = card_btn.pixels_fit(&still, SurfaceFit::Fill);
            rendered_media = true;
        }
    }

    if !rendered_media {
        if poster_failed {
            let retry_poster = item.poster.clone();
            let retry_gif = item.hover_gif.clone();
            card_btn = card_btn.center().child(
                col()
                    .gap(4.0)
                    .center()
                    .px(8.0)
                    .child(
                        text(item.title.clone())
                            .font(type_label())
                            .color(fg_secondary())
                            .truncate(),
                    )
                    .child(
                        Btn::quiet(format!("dc-gif-retry-{}", item.idx), "Retry").on_press(
                            move |s: &mut AppState| {
                                if let Some(ref p) = retry_poster {
                                    s.retry_remote_image(p, 190.0);
                                }
                                if let Some(ref g) = retry_gif {
                                    s.retry_remote_image(g, 190.0);
                                }
                            },
                        ),
                    ),
            );
        } else {
            card_btn = card_btn.center().child(
                text(if item.title.is_empty() {
                    "GIF".to_string()
                } else {
                    item.title.clone()
                })
                .font(type_label())
                .color(fg_secondary())
                .px(8.0)
                .truncate(),
            );
        }
    }

    let star_btn = el()
        .key(format!("dc-gif-star-{}", item.idx))
        .pin(None, Some(6.0), Some(6.0), None)
        .role("button")
        .label_static(if starred {
            "Remove GIF from favorites"
        } else {
            "Favorite GIF"
        })
        .checked(starred)
        .focusable(true)
        .dc_focus(13.0)
        .size(26.0, 26.0)
        .radius(13.0)
        .fill(BG.alpha(0.86))
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .center()
        .cursor(Cursor::Pointer)
        .hit()
        .press_on_down()
        .press_scale(PRESS_SCALE)
        .on_press(move |s: &mut AppState| {
            s.toggle_gif_favorite(&url_star, &src_star, gw, gh);
        })
        .child(if starred {
            icon_star_filled(16.0, FG)
        } else {
            icon_star(16.0, FG)
        });

    el().grow(1.0)
        .min_w(0.0)
        .h(124.0)
        .child(card_btn)
        .child(star_btn)
}

fn gif_tab_body(s: &AppState, scale: f32) -> El {
    let searching = !s.discord.chat.picker.query.text.trim().is_empty();
    let on_favorites = s.discord.chat.picker.gif_tab == GifTab::Favorites && !searching;

    let mut root = col().grow(1.0).w_full().min_h(0.0).gap(8.0);
    root = root.child(chip_row([
        tab_pill(
            "dc-gif-trending",
            "Trending",
            s.discord.chat.picker.gif_tab == GifTab::Trending,
        )
        .on_press(|s: &mut AppState| {
            s.discord.chat.picker.gif_tab = GifTab::Trending;
            s.discord.chat.picker.query = TextEdit::default();
            s.discord.chat.picker.hovered_gif_key = None;
            s.clear_picker_gif_player();
            s.search_discord_gifs(None);
        }),
        tab_pill(
            "dc-gif-favs",
            "Favorites",
            s.discord.chat.picker.gif_tab == GifTab::Favorites,
        )
        .on_press(|s: &mut AppState| {
            s.discord.chat.picker.gif_tab = GifTab::Favorites;
            s.discord.chat.picker.query = TextEdit::default();
            s.discord.chat.picker.hovered_gif_key = None;
            s.clear_picker_gif_player();
            s.ensure_gif_favorites_loaded();
        }),
    ]));

    let items: Vec<GifRowItem> = if on_favorites {
        s.discord
            .chat
            .picker
            .gif_favorites
            .iter()
            .filter(|g| !g.src.trim().is_empty())
            .enumerate()
            .map(|(idx, g)| {
                let media = exo_rpc::remote_art::classify_picker_gif(&g.src, None, None, g.format);
                GifRowItem {
                    idx,
                    key: format!("fav:{}:{}", idx, g.url),
                    url: g.url.clone(),
                    raw_src: g.src.clone(),
                    poster: media.poster_url,
                    hover_video: media.hover_video_url,
                    hover_gif: media.hover_gif_url,
                    title: "Favorite GIF".into(),
                    width: g.width,
                    height: g.height,
                }
            })
            .collect()
    } else {
        s.discord
            .chat
            .picker
            .gifs
            .iter()
            .filter(|g| {
                !g.src.trim().is_empty()
                    || g.preview.as_deref().is_some_and(|u| !u.trim().is_empty())
                    || g.gif_src.as_deref().is_some_and(|u| !u.trim().is_empty())
            })
            .enumerate()
            .map(|(idx, g)| {
                let media = exo_rpc::remote_art::classify_picker_gif(
                    &g.src,
                    g.preview.as_deref(),
                    g.gif_src.as_deref(),
                    2,
                );
                let raw_src = if !g.src.trim().is_empty() {
                    g.src.clone()
                } else {
                    g.gif_src
                        .clone()
                        .or_else(|| g.preview.clone())
                        .unwrap_or_default()
                };
                GifRowItem {
                    idx,
                    key: format!("gif:{}:{}", idx, g.url),
                    url: g.url.clone(),
                    raw_src,
                    poster: media.poster_url,
                    hover_video: media.hover_video_url,
                    hover_gif: media.hover_gif_url,
                    title: g.title.clone().unwrap_or_else(|| "GIF".into()),
                    width: g.width,
                    height: g.height,
                }
            })
            .collect()
    };

    if s.discord.chat.picker.gifs_loading && items.is_empty() {
        return root.child(
            el().grow(1.0).w_full().py(24.0).center().child(
                text("Loading GIFs…")
                    .font(type_detail())
                    .color(fg_secondary()),
            ),
        );
    }

    if items.is_empty() {
        if !on_favorites && let Some(ref err) = s.discord.chat.picker.gifs_error {
            return root.child(
                col()
                    .grow(1.0)
                    .w_full()
                    .py(24.0)
                    .gap(10.0)
                    .center()
                    .child(text(err.clone()).font(type_detail()).color(bad()))
                    .child(
                        Btn::quiet("dc-gif-reload", "Retry").on_press(|s: &mut AppState| {
                            let q = s.discord.chat.picker.query.text.trim().to_string();
                            s.search_discord_gifs(if q.is_empty() { None } else { Some(&q) });
                        }),
                    ),
            );
        }
        let empty = if on_favorites {
            "Star a GIF to keep it here."
        } else if searching {
            "No GIFs found."
        } else {
            "Nothing trending right now."
        };
        return root.child(
            el().grow(1.0)
                .w_full()
                .py(24.0)
                .center()
                .child(text(empty).font(type_detail()).color(fg_secondary())),
        );
    }

    let pairs: Rc<Vec<Vec<GifRowItem>>> =
        Rc::new(items.chunks(2).map(|chunk| chunk.to_vec()).collect());
    let count = pairs.len();
    let pairs_keys = Rc::clone(&pairs);
    let pairs_build = Rc::clone(&pairs);
    let pairs_vis = Rc::clone(&pairs);

    root.child(
        col()
            .key("dc-gif-scroll")
            .grow(1.0)
            .w_full()
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .scroll_fade(dc_scroll_fade())
            .child(
                col()
                    .key("dc-gif-rows")
                    .w_full()
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        count,
                        130.0,
                        move |_: &AppState, i| {
                            let first_url =
                                pairs_keys[i].first().map(|g| g.url.as_str()).unwrap_or("");
                            Cow::Owned(format!("dc-gif-row-{i}-{first_url}"))
                        },
                        move |s: &AppState, i| {
                            let starred: HashSet<&str> = s
                                .discord
                                .chat
                                .picker
                                .gif_favorites
                                .iter()
                                .map(|g| g.url.as_str())
                                .collect();
                            let pair = &pairs_build[i];
                            let mut r = row().w_full().pb(6.0).gap(6.0);
                            for item in pair {
                                r = r.child(render_gif_card(
                                    s,
                                    item,
                                    starred.contains(item.url.as_str()),
                                    scale,
                                ));
                            }
                            if pair.len() == 1 {
                                r = r.child(el().grow(1.0).min_w(0.0));
                            }
                            r
                        },
                    )
                    .on_visible_rows(move |s: &mut AppState, range| {
                        if s.discord.chat.gif_pool.borrow().picker_player.is_none() {
                            return false;
                        }
                        let start = range.start.min(pairs_vis.len());
                        let end = range.end.min(pairs_vis.len());
                        let visible_keys: HashSet<&str> = pairs_vis[start..end]
                            .iter()
                            .flat_map(|pair| pair.iter().map(|g| g.key.as_str()))
                            .collect();
                        if s.discord
                            .chat
                            .gif_pool
                            .borrow_mut()
                            .prune_picker_outside_keys(&visible_keys)
                            && s.discord
                                .chat
                                .picker
                                .hovered_gif_key
                                .as_deref()
                                .is_some_and(|k| !visible_keys.contains(k))
                        {
                            s.discord.chat.picker.hovered_gif_key = None;
                        }
                        false
                    }),
            ),
    )
}

#[derive(Clone)]
struct StickerRowItem {
    id: String,
    name: String,
    format: i32,
    usable: bool,
}

#[derive(Clone)]
enum StickerVirtualRow {
    Header {
        key: String,
        title: String,
    },
    Row {
        key: String,
        is_fav_section: bool,
        items: Vec<StickerRowItem>,
    },
}

impl StickerVirtualRow {
    fn key(&self) -> &str {
        match self {
            Self::Header { key, .. } | Self::Row { key, .. } => key,
        }
    }
}

fn sticker_visible_in_picker(s: &AppState, st_id: &str, format: i32) -> bool {
    if format != 3 {
        return true;
    }
    s.status == HostStatus::Connected
        || s.discord
            .chat
            .picker
            .sticker_lottie_json
            .get(st_id)
            .is_some_and(Option::is_some)
}

fn build_sticker_virtual_rows(s: &AppState, cols: usize) -> Vec<StickerVirtualRow> {
    let q = s.discord.chat.picker.query.text.trim().to_lowercase();
    let mut rows = Vec::new();

    if q.is_empty() && !s.discord.chat.picker.sticker_favorites.is_empty() {
        let mut favs = Vec::new();
        for fav_id in &s.discord.chat.picker.sticker_favorites {
            for group in &s.discord.chat.picker.stickers {
                if let Some(st) = group
                    .stickers
                    .iter()
                    .find(|st| &st.id == fav_id && sticker_visible_in_picker(s, &st.id, st.format))
                {
                    favs.push(StickerRowItem {
                        id: st.id.clone(),
                        name: st.name.clone(),
                        format: st.format,
                        usable: group.usable,
                    });
                    break;
                }
            }
        }
        if !favs.is_empty() {
            rows.push(StickerVirtualRow::Header {
                key: "dc-strow-hdr-fav".into(),
                title: "Favorites".into(),
            });
            for (ci, chunk) in favs.chunks(cols).enumerate() {
                rows.push(StickerVirtualRow::Row {
                    key: format!("dc-strow-fav-{ci}"),
                    is_fav_section: true,
                    items: chunk.to_vec(),
                });
            }
        }
    }

    for (gi, group) in s.discord.chat.picker.stickers.iter().enumerate() {
        let matching: Vec<StickerRowItem> = group
            .stickers
            .iter()
            .filter(|st| {
                sticker_visible_in_picker(s, &st.id, st.format)
                    && (q.is_empty() || st.name.to_lowercase().contains(&q))
            })
            .map(|st| StickerRowItem {
                id: st.id.clone(),
                name: st.name.clone(),
                format: st.format,
                usable: group.usable,
            })
            .collect();
        if matching.is_empty() {
            continue;
        }
        let header = group.name.clone();
        rows.push(StickerVirtualRow::Header {
            key: format!("dc-strow-hdr-{gi}-{}", group.id),
            title: header,
        });
        for (ci, chunk) in matching.chunks(cols).enumerate() {
            rows.push(StickerVirtualRow::Row {
                key: format!("dc-strow-{gi}-{ci}"),
                is_fav_section: false,
                items: chunk.to_vec(),
            });
        }
    }

    rows
}

fn render_sticker_tile(
    s: &AppState,
    st: &StickerRowItem,
    is_fav_section: bool,
    is_fav: bool,
    scale: f32,
) -> El {
    let locked = !st.usable;
    let st_id = st.id.clone();
    let fav_id = st.id.clone();
    let key_fav_id = st.id.clone();
    let star_id = st.id.clone();
    let hover_id = st.id.clone();
    let prefix = if is_fav_section { "fav-" } else { "" };
    let hovered = s.discord.chat.picker.hovered_sticker_id.as_deref() == Some(st.id.as_str());
    let animate = matches!(st.format, 2 | 4) && s.discord_sticker_should_animate(hovered);

    let mut tile = col()
        .key(format!("dc-st-{prefix}{}", st.id))
        .role("button")
        .label(st.name.clone())
        .disabled(locked)
        .focusable(!locked)
        .w(88.0)
        .padding(6.0)
        .gap(4.0)
        .center()
        .radius(RADIUS_SMALL)
        .fill(placeholder_fill())
        .opacity(if locked { DISABLED_ALPHA } else { 1.0 })
        .cursor(if locked {
            Cursor::NotAllowed
        } else {
            Cursor::Pointer
        })
        .hit()
        .motion(MOTION_OUT);

    if st.format == 3 {
        s.queue_lottie_sticker_fetch(&st.id);
        if let Some(shape) = s.lottie_sticker_shape(&st.id) {
            tile = tile.child(canvas(shape).size(64.0, 64.0));
        } else {
            tile = tile.child(
                el().size(64.0, 64.0)
                    .radius(8.0)
                    .fill(BG)
                    .center()
                    .child(text("Sticker").font(type_label()).color(fg_secondary())),
            );
        }
    } else {
        let still_url = sticker_cdn_url_for_motion(&st.id, st.format, 96, false);
        let anim_url = animate
            .then(|| sticker_cdn_url_for_motion(&st.id, st.format, 96, true))
            .flatten();
        let img = anim_url
            .as_deref()
            .and_then(|u| s.remote_image_sized(u, 64.0, scale))
            .or_else(|| {
                still_url
                    .as_deref()
                    .and_then(|u| s.remote_image_sized(u, 64.0, scale))
            });
        if let Some(img) = img {
            tile = tile.child(
                el().size(64.0, 64.0)
                    .pixels_fit(img.pixels(), SurfaceFit::Fit),
            );
        } else {
            tile = tile.child(
                el().size(64.0, 64.0)
                    .radius(8.0)
                    .fill(BG)
                    .center()
                    .child(text("Sticker").font(type_label()).color(fg_secondary())),
            );
        }
    }

    tile = tile.child(
        text(st.name.clone())
            .font(type_label())
            .color(fg_secondary())
            .w_full()
            .truncate(),
    );

    if !locked {
        tile = tile
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .press_on_down()
            .press_scale(PRESS_SCALE)
            .dc_focus(RADIUS_SMALL)
            .on_hover_change(move |s: &mut AppState, on, _| {
                if on {
                    s.discord.chat.picker.hovered_sticker_id = Some(hover_id.clone());
                } else if s.discord.chat.picker.hovered_sticker_id.as_deref()
                    == Some(hover_id.as_str())
                {
                    s.discord.chat.picker.hovered_sticker_id = None;
                }
            })
            .on_key(move |s: &mut AppState, ev, _| {
                if matches!(&ev.key, Key::Text(t) if t.eq_ignore_ascii_case("f") || t == "*") {
                    s.toggle_sticker_favorite(&key_fav_id);
                    true
                } else {
                    false
                }
            })
            .on_press(move |s: &mut AppState| s.send_discord_sticker(&st_id))
            .on_secondary_press(move |s: &mut AppState, _, _| {
                s.toggle_sticker_favorite(&fav_id);
            });
    }

    let mut wrap = el().w(88.0).child(tile);
    if !locked {
        let star_label = if is_fav {
            format!("Remove {} from favorites", st.name)
        } else {
            format!("Favorite {}", st.name)
        };
        wrap = wrap.child(
            el().key(format!("dc-st-star-{prefix}{}", st.id))
                .pin(None, Some(3.0), Some(3.0), None)
                .role("button")
                .label(star_label)
                .checked(is_fav)
                .focusable(true)
                .dc_focus(12.0)
                .size(24.0, 24.0)
                .radius(12.0)
                .fill(BG.alpha(0.86))
                .hover(hover_fill())
                .press(pressed_fill())
                .hover_motion(MOTION_IN, MOTION_OUT)
                .motion(MOTION_OUT)
                .center()
                .cursor(Cursor::Pointer)
                .hit()
                .press_on_down()
                .press_scale(PRESS_SCALE)
                .on_press(move |s: &mut AppState| s.toggle_sticker_favorite(&star_id))
                .child(if is_fav {
                    icon_star_filled(12.0, FG)
                } else {
                    icon_star(12.0, FG)
                }),
        );
    }
    wrap
}

fn sticker_tab_body(s: &AppState, inner_w: f32, scale: f32) -> El {
    let cols = ((inner_w + 6.0) / 94.0).floor().clamp(2.0, 4.0) as usize;
    let rows = Rc::new(build_sticker_virtual_rows(s, cols));
    let q = s.discord.chat.picker.query.text.trim();

    if rows.is_empty() {
        let msg = if s.discord.chat.picker.stickers_loading {
            "Loading stickers…"
        } else if q.is_empty() {
            "No stickers available."
        } else {
            "No stickers match."
        };
        return el()
            .key("dc-sticker-scroll")
            .grow(1.0)
            .w_full()
            .min_h(0.0)
            .py(24.0)
            .center()
            .child(text(msg).font(type_detail()).color(fg_secondary()));
    }

    let count = rows.len();
    let rows_keys = Rc::clone(&rows);
    let rows_build = Rc::clone(&rows);

    col()
        .key("dc-sticker-scroll")
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_fade(dc_scroll_fade())
        .child(
            col()
                .key("dc-sticker-rows")
                .w_full()
                .growth(GrowthSpec::default())
                .virtual_rows(
                    count,
                    108.0,
                    move |_: &AppState, i| Cow::Owned(rows_keys[i].key().to_string()),
                    move |s: &AppState, i| match &rows_build[i] {
                        StickerVirtualRow::Header { key, title } => row()
                            .key(key.clone())
                            .w_full()
                            .h(24.0)
                            .pt(6.0)
                            .center_y()
                            .child(text(title.clone()).font(type_label()).color(fg_secondary())),
                        StickerVirtualRow::Row {
                            key,
                            is_fav_section,
                            items,
                        } => {
                            let mut r = row().key(key.clone()).w_full().pb(6.0).gap(6.0);
                            for st in items {
                                let is_fav = s
                                    .discord
                                    .chat
                                    .picker
                                    .sticker_favorites
                                    .iter()
                                    .any(|id| id == &st.id);
                                r = r.child(render_sticker_tile(
                                    s,
                                    st,
                                    *is_fav_section,
                                    is_fav,
                                    scale,
                                ));
                            }
                            r
                        }
                    },
                ),
        )
}

fn ac_option_row(key: impl Into<String>, label: impl Into<String>, height: f32) -> El {
    row()
        .key(key)
        .role("option")
        .label(label)
        .focusable(true)
        .dc_focus(RADIUS_SMALL)
        .w_full()
        .h(height)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(RADIUS_SMALL)
        .hover(hover_fill())
        .press(pressed_fill())
        .hover_motion(MOTION_IN, MOTION_OUT)
        .motion(MOTION_OUT)
        .cursor(Cursor::Pointer)
        .hit()
        .press_on_down()
        .press_scale(ROW_PRESS_SCALE)
}

pub fn mention_autocomplete_popover(s: &AppState, channel_id: &str, scale: f32) -> Option<El> {
    if s.discord.chat.apps.active_command.is_some() {
        return None;
    }
    let text_now = s.discord.chat.composer.text.as_str();
    let (_, sigil, raw_q) = active_mention_token(text_now)?;
    if s.discord.chat.autocomplete.dismissed_token.as_deref() == Some(text_now) {
        return None;
    }
    let q = raw_q.to_lowercase();
    let mut rows: Vec<El> = Vec::new();

    match sigil {
        '@' => {
            let mut seen = HashSet::new();
            let mut users = Vec::new();
            if let Some(msgs) = s.discord.chat.messages_by_channel.get(channel_id) {
                for m in msgs.iter().rev() {
                    if seen.insert(m.author.id.clone()) {
                        users.push(m.author.clone());
                    }
                }
            }
            for u in &s.discord.chat.autocomplete.users {
                if seen.insert(u.id.clone()) {
                    users.push(u.clone());
                }
            }
            for u in users
                .into_iter()
                .filter(|u| {
                    q.is_empty()
                        || u.username.to_lowercase().contains(&q)
                        || u.global_name
                            .as_deref()
                            .is_some_and(|g| g.to_lowercase().contains(&q))
                })
                .take(7)
            {
                let display = u
                    .global_name
                    .clone()
                    .filter(|g| !g.is_empty())
                    .unwrap_or_else(|| u.username.clone());
                let insert = format!("@{display}");
                let raw = format!("<@{}>", u.id);
                let av = u.avatar_url();
                rows.push(
                    ac_option_row(format!("dc-ac-u-{}", u.id), display.clone(), 34.0)
                        .on_press(move |s: &mut AppState| {
                            s.apply_autocomplete_selection(&insert, Some(&raw));
                        })
                        .child(avatar_box(
                            s,
                            av.as_deref(),
                            &display,
                            22.0,
                            11.0,
                            None,
                            false,
                            scale,
                        ))
                        .child(text(display).font(type_detail()).color(FG))
                        .child(
                            text(u.username)
                                .font(type_label())
                                .color(fg_secondary())
                                .grow(1.0)
                                .truncate(),
                        ),
                );
            }
            for role in s
                .discord
                .chat
                .autocomplete
                .roles
                .iter()
                .filter(|r| q.is_empty() || r.name.to_lowercase().contains(&q))
                .take(4)
            {
                let insert = format!("@{}", role.name);
                let raw = format!("<@&{}>", role.id);
                rows.push(
                    ac_option_row(format!("dc-ac-r-{}", role.id), role.name.clone(), 32.0)
                        .on_press(move |s: &mut AppState| {
                            s.apply_autocomplete_selection(&insert, Some(&raw));
                        })
                        .child(text("@").font(type_detail()).color(fg_secondary()))
                        .child(text(role.name.clone()).font(type_detail()).color(FG)),
                );
            }
            if s.discord.active_guild_id.is_some() {
                for (name, desc) in [
                    ("everyone", "Notify everyone who can view this channel"),
                    ("here", "Notify everyone online in this channel"),
                ] {
                    if name.starts_with(&q) {
                        let ins = format!("@{name}");
                        rows.push(
                            ac_option_row(format!("dc-ac-g-{name}"), ins.clone(), 32.0)
                                .on_press(move |s: &mut AppState| {
                                    s.apply_autocomplete_selection(&ins, None);
                                })
                                .child(text(format!("@{name}")).font(type_detail()).color(FG))
                                .child(
                                    text(desc)
                                        .font(type_label())
                                        .color(fg_secondary())
                                        .grow(1.0)
                                        .truncate(),
                                ),
                        );
                    }
                }
            }
        }
        '#' => {
            for ch in s
                .discord
                .chat
                .autocomplete
                .channels
                .iter()
                .filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q))
                .take(8)
            {
                let insert = format!("#{}", ch.name);
                let raw = format!("<#{}>", ch.id);
                rows.push(
                    ac_option_row(format!("dc-ac-c-{}", ch.id), insert.clone(), 32.0)
                        .on_press(move |s: &mut AppState| {
                            s.apply_autocomplete_selection(&insert, Some(&raw));
                        })
                        .child(icon_hash(16.0, fg_secondary()))
                        .child(text(ch.name.clone()).font(type_detail()).color(FG))
                        .child(
                            text(ch.category.clone().unwrap_or_default())
                                .font(type_label())
                                .color(fg_secondary())
                                .grow(1.0)
                                .truncate(),
                        ),
                );
            }
        }
        ':' => {
            if let Some(ref data) = s.discord.chat.picker.emojis {
                'guilds: for g in &data.guilds {
                    for em in g
                        .emojis
                        .iter()
                        .filter(|e| e.native && e.name.to_lowercase().contains(&q))
                        .take(4)
                    {
                        if rows.len() >= 10 {
                            break 'guilds;
                        }
                        let insert = format!(
                            "<{}:{}:{}>",
                            if em.animated { "a" } else { "" },
                            em.name,
                            em.id
                        );
                        rows.push(
                            ac_option_row(
                                format!("dc-ac-em-{}", em.id),
                                emoji_aria_label(&em.name),
                                32.0,
                            )
                            .on_press(move |s: &mut AppState| {
                                s.apply_autocomplete_selection(&insert, None);
                            })
                            .child(text(format!(":{}:", em.name)).font(type_detail()).color(FG))
                            .child(
                                text(g.name.clone())
                                    .font(type_label())
                                    .color(fg_secondary()),
                            ),
                        );
                    }
                }
            }
            for (_, group) in UNICODE_EMOJI_GROUPS {
                for &(name, ch) in *group {
                    if rows.len() >= 10 {
                        break;
                    }
                    if name.contains(&q) {
                        let ins = ch.to_string();
                        rows.push(
                            ac_option_row(format!("dc-ac-u-{name}"), emoji_aria_label(name), 32.0)
                                .on_press(move |s: &mut AppState| {
                                    s.apply_autocomplete_selection(&ins, None);
                                })
                                .child(text(ch).font(type_body()).color(FG))
                                .child(text(format!(":{name}:")).font(type_detail()).color(FG)),
                        );
                    }
                }
            }
        }
        _ => {}
    }

    if rows.is_empty() {
        return None;
    }

    let mut panel = material(
        col()
            .key("dc-mention-ac")
            .role("listbox")
            .label("Suggestions")
            .w_full()
            .padding(6.0)
            .gap(2.0)
            .transition(picker_pop_transition())
            .on_key(|s: &mut AppState, ev, tx| {
                if ev.key == Key::Escape {
                    s.discord.chat.autocomplete.dismissed_token =
                        Some(s.discord.chat.composer.text.clone());
                    tx.focus("dc-composer-input", false);
                    true
                } else {
                    false
                }
            }),
        Material::Smoke,
        Ground::Void,
    )
    .raise();
    for r in rows {
        panel = panel.child(r);
    }
    Some(panel)
}

pub fn slash_command_list_popover(s: &AppState, channel_id: &str) -> Option<El> {
    if s.discord.chat.apps.active_command.is_some() {
        return None;
    }
    let raw = s.discord.chat.composer.text.as_str();
    let rest = raw.strip_prefix('/')?;
    if rest.contains(' ') {
        return None;
    }
    if s.discord.chat.autocomplete.dismissed_token.as_deref() == Some(raw) {
        return None;
    }
    let q = rest.to_lowercase();
    let loading = s.discord.chat.apps.loading_channel.as_deref() == Some(channel_id);
    let entries: Vec<SlashCommandEntry> = s
        .discord
        .chat
        .apps
        .commands_by_channel
        .get(channel_id)
        .map(|(cmds, apps)| flatten_slash_commands(cmds, apps))
        .unwrap_or_default()
        .into_iter()
        .filter(|e| {
            if q.is_empty() {
                return true;
            }
            let full = std::iter::once(e.command.name.as_str())
                .chain(e.path.iter().map(String::as_str))
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            full.contains(&q)
        })
        .take(12)
        .collect();

    let mut panel = material(
        col()
            .key("dc-slash-list")
            .role("listbox")
            .label("Slash commands")
            .w_full()
            .padding(6.0)
            .gap(2.0)
            .transition(picker_pop_transition())
            .on_key(|s: &mut AppState, ev, tx| {
                if ev.key == Key::Escape {
                    s.discord.chat.autocomplete.dismissed_token =
                        Some(s.discord.chat.composer.text.clone());
                    tx.focus("dc-composer-input", false);
                    true
                } else {
                    false
                }
            }),
        Material::Smoke,
        Ground::Void,
    )
    .raise();

    if loading && entries.is_empty() {
        panel = panel.child(
            el().px(10.0).py(8.0).child(
                text("Loading commands…")
                    .font(type_detail())
                    .color(fg_secondary()),
            ),
        );
    } else if entries.is_empty() {
        panel = panel.child(
            el().px(10.0).py(8.0).child(
                text("No commands match.")
                    .font(type_detail())
                    .color(fg_secondary()),
            ),
        );
    } else {
        for entry in entries {
            let full_name = std::iter::once(entry.command.name.as_str())
                .chain(entry.path.iter().map(String::as_str))
                .collect::<Vec<_>>()
                .join(" ");
            let app_name = entry
                .app
                .as_ref()
                .map(|a| a.name.clone())
                .unwrap_or_default();
            let desc = entry.description.clone();
            let key = format!("dc-cmd-{}-{}", entry.command.id, entry.path.join("_"));
            panel = panel.child(
                ac_option_row(key, format!("/{full_name}"), 36.0)
                    .on_press(move |s: &mut AppState| s.select_slash_command(entry.clone()))
                    .child(text(format!("/{full_name}")).font(type_control()).color(FG))
                    .child(
                        text(desc)
                            .font(type_detail())
                            .color(fg_secondary())
                            .grow(1.0)
                            .truncate(),
                    )
                    .child(text(app_name).font(type_label()).color(fg_secondary())),
            );
        }
    }

    Some(panel)
}

pub fn slash_command_form(s: &AppState) -> Option<El> {
    let cmd = s.discord.chat.apps.active_command.as_ref()?;
    let full_name = std::iter::once(cmd.entry.command.name.as_str())
        .chain(cmd.entry.path.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ");

    let mut form_row = row().w_full().gap(6.0).flex_wrap().center_y().child(
        el().px(8.0)
            .py(4.0)
            .radius(RADIUS_PILL)
            .fill(exo_kit::track_fill())
            .child(text(format!("/{full_name}")).font(type_detail()).color(FG)),
    );

    for opt in &cmd.entry.options {
        if !cmd.used_options.contains(&opt.name) {
            continue;
        }
        let opt_name = opt.name.clone();
        if opt.kind == 5 {
            let cur = cmd.bool_values.get(&opt.name).copied();
            let on_true = opt_name.clone();
            let on_false = opt_name.clone();
            form_row = form_row.child(
                row()
                    .role("radiogroup")
                    .focus_group()
                    .px(8.0)
                    .py(3.0)
                    .gap(4.0)
                    .center_y()
                    .radius(RADIUS_SMALL)
                    .fill(placeholder_fill())
                    .child(
                        text(format!("{}:", opt.name))
                            .font(type_label())
                            .color(fg_secondary()),
                    )
                    .child(
                        tab_pill(
                            &format!("dc-cmd-b-t-{}", opt.name),
                            "True",
                            cur == Some(true),
                        )
                        .role("radio")
                        .on_press(move |s: &mut AppState| {
                            if let Some(ref mut c) = s.discord.chat.apps.active_command {
                                c.bool_values.insert(on_true.clone(), true);
                            }
                        }),
                    )
                    .child(
                        tab_pill(
                            &format!("dc-cmd-b-f-{}", opt.name),
                            "False",
                            cur == Some(false),
                        )
                        .role("radio")
                        .on_press(move |s: &mut AppState| {
                            if let Some(ref mut c) = s.discord.chat.apps.active_command {
                                c.bool_values.insert(on_false.clone(), false);
                            }
                        }),
                    ),
            );
        } else {
            let empty = TextEdit::default();
            let edit_ref = cmd.values.get(&opt.name).unwrap_or(&empty);
            let opt_k = opt.name.clone();
            let placeholder = opt
                .description
                .clone()
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| opt.name.clone());
            form_row = form_row.child(
                row()
                    .px(8.0)
                    .py(4.0)
                    .gap(6.0)
                    .center_y()
                    .radius(RADIUS_SMALL)
                    .fill(placeholder_fill())
                    .child(
                        text(format!("{}:", opt.name))
                            .font(type_label())
                            .color(fg_secondary()),
                    )
                    .child(
                        text_input(edit_ref, type_detail())
                            .key(format!("dc-cmd-opt-{}", opt.name))
                            .label(opt.name.clone())
                            .w(140.0)
                            .single_line()
                            .color(FG)
                            .placeholder_when_idle(edit_ref, placeholder, fg_secondary())
                            .on_edit(edit_access(move |s: &mut AppState| {
                                match s.discord.chat.apps.active_command.as_mut() {
                                    Some(cmd) => cmd.values.entry(opt_k.clone()).or_default(),
                                    None => &mut s.ui_discard_edit,
                                }
                            }))
                            .on_submit(|s: &mut AppState, _| s.run_active_slash_command()),
                    ),
            );
        }
    }

    for opt in &cmd.entry.options {
        if cmd.used_options.contains(&opt.name) {
            continue;
        }
        let name_c = opt.name.clone();
        form_row = form_row.child(
            Btn::quiet(format!("dc-cmd-add-{}", opt.name), opt.name.clone())
                .aria_label(format!("Add {}", opt.name))
                .compact()
                .icon(icon_plus(12.0, FG))
                .on_press(move |s: &mut AppState| {
                    if let Some(ref mut c) = s.discord.chat.apps.active_command {
                        c.used_options.push(name_c.clone());
                        c.focused_option = Some(name_c.clone());
                    }
                }),
        );
    }

    let mut wrap = col().w_full().gap(6.0).child(
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(col().grow(1.0).min_w(0.0).child(form_row))
            .child(
                Btn::quiet("dc-cmd-cancel", "Cancel").on_press(|s: &mut AppState| {
                    s.discord.chat.apps.active_command = None;
                }),
            )
            .child(
                Btn::primary("dc-cmd-run", if cmd.busy { "Sending…" } else { "Run" })
                    .busy(cmd.busy)
                    .on_press(|s: &mut AppState| s.run_active_slash_command()),
            ),
    );
    if let Some(ref err) = cmd.error {
        wrap = wrap.child(text(err.clone()).font(type_label()).color(bad()));
    }
    Some(wrap)
}

pub fn app_modal_overlay(s: &AppState) -> Option<El> {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let active = s.discord.chat.apps.active_modal.as_ref()?;
    let mut fields_col = col().w_full().gap(10.0);
    let mut first_input = true;

    for (idx, comp) in active.modal.components.iter().enumerate() {
        if comp.kind == 10 {
            if let Some(ref body) = comp.content {
                fields_col = fields_col.child(
                    text(body.clone())
                        .font(type_body())
                        .color(fg_secondary())
                        .w_full()
                        .wrap(),
                );
            }
            continue;
        }
        let inners: Vec<(&exo_rpc::DiscordAppComponent, Option<&str>)> = if comp.kind == 1 {
            comp.components
                .iter()
                .map(|c| (c, c.label.as_deref()))
                .collect()
        } else if comp.kind == 18 {
            comp.component
                .as_deref()
                .into_iter()
                .map(|c| (c, comp.label.as_deref().or(c.label.as_deref())))
                .collect()
        } else {
            Vec::new()
        };
        for (inner_idx, (field, label)) in inners.into_iter().enumerate() {
            let cid = field
                .custom_id
                .clone()
                .unwrap_or_else(|| format!("field-{idx}-{inner_idx}"));
            let label_str = label.unwrap_or("Input").to_string();
            if field.kind == 23 {
                let checked = active.bool_values.get(&cid).copied().unwrap_or(false);
                let cid_t = cid.clone();
                fields_col = fields_col.child(
                    row()
                        .w_full()
                        .justify_between()
                        .center_y()
                        .child(text(label_str.clone()).font(type_detail()).color(FG))
                        .child(
                            switch_pill_keyed(format!("dc-am-chk-{cid}"), label_str, checked)
                                .on_press(move |s: &mut AppState| {
                                    if let Some(ref mut m) = s.discord.chat.apps.active_modal {
                                        let cur =
                                            m.bool_values.get(&cid_t).copied().unwrap_or(false);
                                        m.bool_values.insert(cid_t.clone(), !cur);
                                    }
                                }),
                        ),
                );
            } else {
                let empty = TextEdit::default();
                let edit_ref = active.text_values.get(&cid).unwrap_or(&empty);
                let cid_e = cid.clone();
                let placeholder = field.placeholder.clone().unwrap_or_default();
                let is_para = field.style == Some(2);
                let mut input = text_input(edit_ref, type_body())
                    .key(format!("dc-am-in-{cid}"))
                    .label(label_str.clone())
                    .w_full()
                    .color(FG)
                    .placeholder_when_idle(edit_ref, placeholder, fg_secondary())
                    .on_edit(edit_access(move |s: &mut AppState| {
                        match s.discord.chat.apps.active_modal.as_mut() {
                            Some(modal) => modal.text_values.entry(cid_e.clone()).or_default(),
                            None => &mut s.ui_discard_edit,
                        }
                    }));
                if first_input {
                    input = input.autofocus();
                    first_input = false;
                }
                if !is_para {
                    input = input.single_line();
                } else {
                    input = rune::auto_grow(input, 3, 6);
                }
                fields_col = fields_col.child(
                    col()
                        .w_full()
                        .gap(4.0)
                        .child(text(label_str).font(type_detail()).color(fg_secondary()))
                        .child(if is_para {
                            exo_kit::text_field(input).py(8.0).items_start()
                        } else {
                            exo_kit::text_field(input)
                        }),
                );
            }
        }
    }

    if let Some(ref err) = active.error {
        fields_col = fields_col.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }

    let (w, max_h) = dc_modal_size(s, 460.0, 560.0);
    let footer = dc_modal_footer([
        Btn::quiet("dc-am-cancel", "Cancel")
            .on_press(|s: &mut AppState| s.discord.chat.apps.active_modal = None),
        Btn::primary(
            "dc-am-submit",
            if active.busy {
                "Submitting…"
            } else {
                "Submit"
            },
        )
        .busy(active.busy)
        .on_press(|s: &mut AppState| s.submit_active_app_modal()),
    ]);

    Some(dc_finish_modal(
        modal_host("dc-app-modal-card", |s: &mut AppState| {
            s.discord.chat.apps.active_modal = None
        })
        .label(active.modal.title.clone())
        .material(Material::Raised)
        .width(w)
        .max_h(max_h)
        .header(dc_modal_header_bar(
            active.modal.title.clone(),
            "dc-am-close",
            |s| s.discord.chat.apps.active_modal = None,
        ))
        .child(fields_col)
        .footer(footer)
        .build(),
    ))
}

pub fn reactions_dialog_overlay(s: &AppState, scale: f32) -> Option<El> {
    let _ground = exo_kit::GroundScope::enter(exo_kit::Ground::Raised);
    let dlg = s.discord.chat.reactors_dialog.as_ref()?;
    let msg: Option<&DiscordMessage> = s
        .discord
        .chat
        .messages_by_channel
        .get(&dlg.channel_id)
        .and_then(|list| list.iter().find(|m| m.id == dlg.message_id));

    let mut chips: Vec<(&DiscordReaction, bool, i32)> = Vec::new();
    if let Some(m) = msg {
        for r in &m.reactions {
            let (normal, burst) = r
                .count_details
                .as_ref()
                .map(|d| (d.normal, d.burst))
                .unwrap_or((r.count, 0));
            if burst > 0 {
                chips.push((r, true, burst));
            }
            if normal > 0 {
                chips.push((r, false, normal));
            }
        }
    }

    let mut left_tabs = col().role("tablist").focus_group().w(118.0).gap(4.0);
    for (r, burst, count) in chips {
        let key = r.emoji.key();
        let active = dlg.selected_key == key && dlg.selected_burst == burst;
        let k_click = key.clone();
        let tab_label = if burst {
            format!("{} super reaction, {count}", r.emoji.display())
        } else {
            format!("{}, {count}", r.emoji.display())
        };
        let mut tab = row()
            .key(format!("dc-rtab-{key}-{burst}"))
            .role("tab")
            .label(tab_label)
            .checked(active)
            .focus_selected(active)
            .focusable(true)
            .dc_focus(RADIUS_SMALL)
            .w_full()
            .h(34.0)
            .px(10.0)
            .gap(6.0)
            .center_y()
            .radius(RADIUS_SMALL)
            .fill(if active { selected_fill() } else { TRANSPARENT })
            .hover(hover_fill())
            .press(pressed_fill())
            .hover_motion(MOTION_IN, MOTION_OUT)
            .motion(MOTION_OUT)
            .cursor(Cursor::Pointer)
            .hit()
            .press_on_down()
            .press_scale(ROW_PRESS_SCALE)
            .on_press(move |s: &mut AppState| s.select_reactors_tab(&k_click, burst))
            .child(reaction_emoji_el(s, &r.emoji, scale))
            .child(
                text(count.to_string())
                    .font(type_label())
                    .color(fg_secondary()),
            );
        if burst {
            tab = tab.child(icon_star_filled(12.0, FG));
        }
        if active {
            tab = tab.autofocus();
        }
        left_tabs = left_tabs.child(tab);
    }

    let mut users_list = col().w_full().gap(6.0);
    if let Some(ref err) = dlg.error {
        users_list = users_list.child(
            text(err.clone())
                .font(type_detail())
                .color(bad())
                .w_full()
                .wrap(),
        );
    }
    if dlg.loading && dlg.users.is_empty() {
        users_list = users_list.child(
            text("Loading reactions…")
                .font(type_detail())
                .color(fg_secondary()),
        );
    } else if dlg.users.is_empty() {
        users_list = users_list.child(
            text("No reactions found.")
                .font(type_detail())
                .color(fg_secondary()),
        );
    } else {
        for user in &dlg.users {
            let name = user
                .global_name
                .clone()
                .filter(|g| !g.is_empty())
                .unwrap_or_else(|| user.username.clone());
            let av = user.avatar_url();
            let uid = user.id.clone();
            let mut urow = row()
                .key(format!("dc-reactor-{}", user.id))
                .w_full()
                .h(40.0)
                .px(8.0)
                .gap(10.0)
                .center_y()
                .radius(RADIUS_SMALL)
                .child(avatar_box(
                    s,
                    av.as_deref(),
                    &name,
                    28.0,
                    14.0,
                    None,
                    false,
                    scale,
                ))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text(name).font(type_detail()).color(FG).truncate())
                        .child(
                            text(user.username.clone())
                                .font(type_label())
                                .color(fg_secondary())
                                .truncate(),
                        ),
                );
            if dlg.can_remove {
                urow = urow.child(
                    IconBtn::destructive(
                        format!("dc-reactor-rm-{}", user.id),
                        "Remove reaction",
                        icon_trash(16.0, bad()),
                    )
                    .compact()
                    .on_press(move |s: &mut AppState| s.remove_user_reaction(&uid)),
                );
            }
            users_list = users_list.child(urow);
        }
        if dlg.has_more
            && let Some(last_id) = dlg.users.last().map(|u| u.id.clone())
        {
            users_list = users_list.child(
                Btn::quiet("dc-reactors-more", "Load more")
                    .compact()
                    .busy(dlg.loading)
                    .on_press(move |s: &mut AppState| s.load_reactors_page(Some(&last_id))),
            );
        }
    }

    let (w, max_h) = dc_modal_size(s, 480.0, 380.0);
    let body_h = (max_h - 76.0).max(180.0);
    let split = row()
        .w_full()
        .h(body_h)
        .gap(12.0)
        .child(
            col()
                .h_full()
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(dc_scroll_fade())
                .child(left_tabs)
                .exo_scroll_bar(),
        )
        .child(el().w(1.0).h_full().fill(hairline()))
        .child(
            col()
                .grow(1.0)
                .h_full()
                .min_w(0.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_fade(dc_scroll_fade())
                .child(users_list)
                .exo_scroll_bar(),
        );

    Some(dc_finish_modal(
        modal_host("dc-reactors-card", |s: &mut AppState| {
            s.discord.chat.reactors_dialog = None
        })
        .label("Reactions")
        .material(Material::Raised)
        .width(w)
        .max_h(max_h)
        .header(dc_modal_header_bar("Reactions", "dc-reactors-close", |s| {
            s.discord.chat.reactors_dialog = None
        }))
        .body_padding(16.0, 12.0)
        .child(split)
        .build(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use exo_rpc::{DiscordSticker, DiscordStickerGroup};

    #[test]
    fn picker_hides_gif_and_sticker_tabs_without_art_when_disconnected() {
        let mut s = AppState::default();
        assert!(!show_gif_picker_tab(&s));
        assert!(!show_sticker_picker_tab(&s));

        s.discord.chat.picker.stickers = vec![DiscordStickerGroup {
            id: "g1".into(),
            name: "Lottie Only".into(),
            icon: None,
            usable: true,
            stickers: vec![DiscordSticker {
                id: "st1".into(),
                name: "Wave".into(),
                format: 3,
            }],
        }];
        assert!(!show_sticker_picker_tab(&s));

        s.discord.chat.picker.stickers[0]
            .stickers
            .push(DiscordSticker {
                id: "st2".into(),
                name: "High Five".into(),
                format: 1,
            });
        assert!(show_sticker_picker_tab(&s));

        s.discord.chat.picker.gifs.push(DiscordGif {
            id: "gif1".into(),
            preview: Some("https://media.tenor.com/demo.png".into()),
            ..Default::default()
        });
        assert!(show_gif_picker_tab(&s));
    }

    #[test]
    fn the_picker_hides_hints_and_shop_words_and_floats_on_smoke() {
        use exo_rpc::{DiscordSticker, DiscordStickerGroup};

        let mut s = AppState::default();
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.status = HostStatus::Connected;
        s.discord.chat.picker.open_for_composer = true;
        s.discord.chat.picker.tab = ExpressionTab::Sticker;
        s.discord.chat.picker.stickers.push(DiscordStickerGroup {
            id: "pack-locked".into(),
            name: "Wumpus Pack".into(),
            usable: false,
            stickers: vec![DiscordSticker {
                id: "st-locked".into(),
                name: "Wave".into(),
                format: 1,
            }],
            ..Default::default()
        });

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| {
                el().w_full()
                    .h_full()
                    .fill(BG)
                    .children(expression_picker_popover(st, 1.0))
            },
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let words = rt
            .elements()
            .iter()
            .flat_map(|e| e.text.clone().into_iter().chain(e.label.clone()))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            !words.contains("Press F to favorite"),
            "the picker carries a keyboard hint: {words}"
        );
        assert!(
            !words.contains("Nitro"),
            "the picker names a paid tier: {words}"
        );
        assert!(words.contains("Wumpus Pack"), "{words}");

        let (picker, _) = rt.presented("dc-expr-picker").expect("the picker");
        let glass = rt
            .instances
            .iter()
            .filter(|i| i.params[1] == rune::render::KIND_LIQUID_GLASS)
            .any(|i| {
                (i.rect[0] - picker[0]).abs() <= 3.0
                    && (i.rect[1] - picker[1]).abs() <= 3.0
                    && (i.rect[2] - picker[2]).abs() <= 4.0
                    && (i.rect[3] - picker[3]).abs() <= 4.0
            });
        assert!(glass, "the picker is a floating Smoke surface");
    }

    #[test]
    fn emoji_aria_label_formats_human_readable_names() {
        assert_eq!(emoji_aria_label("tada"), "Party popper");
        assert_eq!(emoji_aria_label("heart_eyes"), "Heart eyes");
        assert_eq!(emoji_aria_label("fire"), "Fire");
    }

    #[test]
    fn expression_picker_clamps_and_closes_on_outside_click() {
        let mut s = AppState::default();
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.discord.chat.picker.open_for_composer = true;

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| {
                el().w_full()
                    .h_full()
                    .children(expression_picker_popover(st, 1.0))
            },
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("dc-expr-picker").is_some());
        assert!(rt.find("dc-exp-search").is_some());
        let elements = rt.elements();
        let emoji_tab = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("dc-exp-emoji"))
            .expect("emoji tab");
        assert_eq!(emoji_tab.role, "tab");
        assert_ne!(
            emoji_tab.fill,
            exo_kit::FG,
            "the selected tab is text and an underline, never a white pill"
        );
        let search = elements
            .iter()
            .position(|e| e.key.as_deref() == Some("dc-exp-search"))
            .expect("search");
        let field = elements[search].parent.expect("search field");
        assert!(
            elements[field].radius >= elements[field].rect[3] * 0.5 - 0.5,
            "the picker search is the kit pill field: {:?}",
            elements[field]
        );

        rt.pointer_down(20.0, 20.0);
        rt.pointer_up(20.0, 20.0);
        rt.frame(2.0 / 60.0);
        assert!(!rt.state.discord.chat.picker.open_for_composer);
    }

    #[test]
    fn emoji_and_sticker_cdn_urls_respect_motion_and_format() {
        assert_eq!(
            emoji_cdn_url("12345", false, 48),
            "https://cdn.discordapp.com/emojis/12345.webp?size=48&quality=lossless"
        );
        assert_eq!(
            emoji_cdn_url("12345", true, 48),
            "https://cdn.discordapp.com/emojis/12345.gif?size=48&quality=lossless"
        );
        assert_eq!(
            sticker_cdn_url_for_motion("99", 1, 160, false).as_deref(),
            Some("https://media.discordapp.net/stickers/99.png?size=160")
        );
        assert_eq!(
            sticker_cdn_url_for_motion("99", 2, 160, false).as_deref(),
            Some("https://media.discordapp.net/stickers/99.png?size=160&passthrough=false")
        );
        assert_eq!(
            sticker_cdn_url_for_motion("99", 2, 160, true).as_deref(),
            Some("https://media.discordapp.net/stickers/99.png?size=160")
        );
        assert_eq!(
            sticker_cdn_url_for_motion("99", 4, 160, false).as_deref(),
            Some("https://media.discordapp.net/stickers/99.gif?size=160&format=webp")
        );
        assert_eq!(
            sticker_cdn_url_for_motion("99", 4, 160, true).as_deref(),
            Some("https://media.discordapp.net/stickers/99.gif?size=160")
        );
        assert_eq!(sticker_cdn_url_for_motion("99", 3, 160, false), None);
    }

    #[test]
    fn connected_picker_keeps_tabs_and_requests_visible_cell_previews() {
        use std::sync::Arc;

        let mut s = AppState::default();
        s.status = HostStatus::Connected;
        s.chrome.top_bar_width = 1280.0;
        s.chrome.window_height = 800.0;
        s.image_cache = Some(rune::ImageCache::new(Arc::new(|| {})));
        s.discord.chat.picker.gif_favorites_loaded = true;
        s.discord.chat.picker.gifs_error = Some("Couldn’t load GIFs. Try again.".into());
        assert!(show_gif_picker_tab(&s));
        assert!(show_sticker_picker_tab(&s));

        s.discord.chat.picker.open_for_composer = true;
        s.discord.chat.picker.tab = ExpressionTab::Gif;
        s.discord.chat.picker.gifs_error = None;
        for i in 0..20 {
            s.discord.chat.picker.gifs.push(DiscordGif {
                id: format!("g-{i}"),
                title: Some(format!("Dance {i}")),
                url: format!("https://tenor.com/view/dance-{i}"),
                src: format!("https://media.tenor.com/id{i}AAAPo/dance-{i}.mp4"),
                gif_src: None,
                preview: None,
                width: 320,
                height: 200,
            });
        }
        let dir = std::env::temp_dir().join(format!("exo-gif-picker-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let poster0 = "https://media.tenor.com/id0AAAAe/dance-0.png";
        let poster_path = exo_rpc::remote_art::cache_path_for(&dir, poster0);
        let tiny_png: &[u8] = &[
            0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H',
            b'D', b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, b'I', b'D', b'A', b'T', 0x78,
            0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99,
            0x3D, 0x1D, 0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82,
        ];
        let _ = std::fs::write(&poster_path, tiny_png);
        s.remote_cache_dir = Some(dir.clone());
        s.startup_disk_art.set(true);

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| {
                el().w_full()
                    .h_full()
                    .children(expression_picker_popover(st, 1.0))
            },
            (1280.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        assert!(rt.find("dc-gif-0").is_some());
        assert!(rt.find("dc-gif-1").is_some());
        assert!(
            rt.find("dc-gif-18").is_none(),
            "off-screen GIF cells must remain virtualized until scrolled into view"
        );
        let loaded_key = format!("rem:{poster0}@{:.0}", crate::image_cache::bucket_dim(190.0));
        assert!(
            rt.state
                .images
                .borrow_mut()
                .get(&loaded_key, rt.state.image_cache.as_ref())
                .is_some(),
            "visible GIF cell must load its derived Tenor poster preview"
        );

        assert!(
            rt.state
                .discord
                .chat
                .gif_pool
                .borrow()
                .picker_player
                .is_none(),
            "idle GIF picker must hold zero video players"
        );
        rt.update(|st, _| {
            let _ = st.acquire_picker_gif_player(
                "gif:0:https://tenor.com/view/dance-0",
                "https://media.tenor.com/id0AAAP1/dance-0.mp4",
            );
            assert!(st.discord.chat.gif_pool.borrow().picker_player.is_some());
            st.switch_expression_tab(ExpressionTab::Sticker);
            st.discord.chat.picker.stickers = vec![DiscordStickerGroup {
                id: "pack:1".into(),
                name: "Wumpus".into(),
                icon: None,
                usable: true,
                stickers: vec![DiscordSticker {
                    id: "lottie-42".into(),
                    name: "Wave".into(),
                    format: 3,
                }],
            }];
        });
        assert!(
            rt.state
                .discord
                .chat
                .gif_pool
                .borrow()
                .picker_player
                .is_none(),
            "switching away from GIF tab must immediately drop the picker player"
        );
        rt.frame(2.0 / 60.0);
        assert!(rt.find("dc-st-lottie-42").is_some());
        assert!(
            rt.state
                .discord
                .chat
                .picker
                .pending_lottie_fetches
                .borrow()
                .iter()
                .any(|id| id == "lottie-42"),
            "visible Lottie sticker cell must queue an on-demand Lottie JSON fetch"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "writes GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_discord_gif_and_picker_proof() {
        use crate::image_cache::{CacheRoom, bucket_dim};
        use crate::state::Room;
        use exo_rpc::{
            DiscordAttachment, DiscordEmbed, DiscordEmbedMedia, DiscordStickerItem, DiscordUser,
        };
        use rune::render::{Gpu, Offscreen};
        use std::sync::Arc;

        let Ok(out_dir) = std::env::var("EXO_PROOF_DIR") else {
            return;
        };
        let out_dir = std::path::PathBuf::from(out_dir);
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");

        let gpu = Gpu::headless();
        let mut renderer = exo_kit::proof::window_renderer(&gpu);

        let make_grad = |cache: &rune::ImageCache,
                         w: u32,
                         h: u32,
                         r0: u8,
                         g0: u8,
                         b0: u8,
                         r1: u8,
                         g1: u8,
                         b1: u8|
         -> rune::Image {
            use image::ImageEncoder;
            let mut rgba = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h {
                for x in 0..w {
                    let tx = x as f32 / (w - 1).max(1) as f32;
                    let ty = y as f32 / (h - 1).max(1) as f32;
                    let r = (f32::from(r0) * (1.0 - tx) + f32::from(r1) * tx) as u8;
                    let g = (f32::from(g0) * (1.0 - ty) + f32::from(g1) * ty) as u8;
                    let b = (f32::from(b0) * (1.0 - tx) + f32::from(b1) * ty) as u8;
                    rgba.extend_from_slice(&[r, g, b, 255]);
                }
            }
            let mut png = Vec::new();
            image::codecs::png::PngEncoder::new(&mut png)
                .write_image(&rgba, w, h, image::ExtendedColorType::Rgba8)
                .expect("encode gradient png");
            let img = cache.load(png);
            let _ = img.wait();
            img
        };

        let poster_ok = "https://images-ext-1.discordapp.net/external/ok/https/media.tenor.com/okAAAAe/wave.png?format=webp";
        let poster_fail = "https://images-ext-1.discordapp.net/external/fail/https/media.tenor.com/failAAAAe/clip.png?format=webp";
        let att_fail = "https://media.discordapp.net/attachments/1/2/broken.gif";
        let att_fail_still = "https://media.discordapp.net/attachments/1/2/broken.gif?format=webp";
        let emoji_url = emoji_cdn_url("555111", false, 48);

        let lottie_wumpus = r#"{"w":120,"h":120,"ip":0,"op":60,"layers":[{"ty":4,"ip":0,"op":60,"ks":{"o":{"a":0,"k":100},"p":{"a":0,"k":[44,54]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0}},"shapes":[{"ty":"el","p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[14,18]}},{"ty":"fl","c":{"a":0,"k":[0.98,0.98,1,1]},"o":{"a":0,"k":100}}]},{"ty":4,"ip":0,"op":60,"ks":{"o":{"a":0,"k":100},"p":{"a":0,"k":[76,54]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0}},"shapes":[{"ty":"el","p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[14,18]}},{"ty":"fl","c":{"a":0,"k":[0.98,0.98,1,1]},"o":{"a":0,"k":100}}]},{"ty":4,"ip":0,"op":60,"ks":{"o":{"a":0,"k":100},"p":{"a":0,"k":[60,60]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":0}},"shapes":[{"ty":"el","p":{"a":0,"k":[0,4]},"s":{"a":0,"k":[84,74]}},{"ty":"fl","c":{"a":0,"k":[0.45,0.52,0.96,1]},"o":{"a":0,"k":100}}]}]}"#;

        for (w, h, tag) in [
            (1920u32, 1080u32, "1920x1080"),
            (1280u32, 800u32, "1280x800"),
            (2560u32, 1440u32, "2560x1440"),
        ] {
            let mut s = AppState::default();
            s.status = HostStatus::Connected;
            s.room = Room::Discord;
            s.chrome.window_focused = true;
            s.chrome.top_bar_width = w as f32;
            s.chrome.window_height = h as f32;
            s.settings.reduce_motion = true;
            let cache = rune::ImageCache::new(Arc::new(|| {}));
            s.install_waker(Arc::new(|| {}));
            s.discord.active_dm_id = Some("dm-proof".into());

            let dim320 = bucket_dim(320.0);
            let dim190 = bucket_dim(190.0);
            let dim22 = bucket_dim(22.0);
            s.images.borrow_mut().insert(
                format!(
                    "rem:{}@{dim320:.0}",
                    exo_rpc::remote_art::canonical_cache_key(poster_ok)
                ),
                Some(make_grad(&cache, 160, 100, 55, 130, 235, 165, 90, 245)),
                CacheRoom::Discord,
                dim320,
                1.0,
            );
            s.images.borrow_mut().insert(
                format!(
                    "rem:{}@{dim320:.0}",
                    exo_rpc::remote_art::canonical_cache_key(poster_fail)
                ),
                Some(make_grad(&cache, 160, 100, 45, 55, 70, 90, 60, 65)),
                CacheRoom::Discord,
                dim320,
                1.0,
            );
            s.images.borrow_mut().insert(
                format!(
                    "rem:{}@{dim320:.0}",
                    exo_rpc::remote_art::canonical_cache_key(att_fail_still)
                ),
                None,
                CacheRoom::Discord,
                dim320,
                1.0,
            );
            s.images.borrow_mut().insert(
                format!(
                    "rem:{}@{dim320:.0}",
                    exo_rpc::remote_art::canonical_cache_key(att_fail)
                ),
                None,
                CacheRoom::Discord,
                dim320,
                1.0,
            );
            s.images.borrow_mut().insert(
                format!(
                    "rem:{}@{dim22:.0}",
                    exo_rpc::remote_art::canonical_cache_key(&emoji_url)
                ),
                Some(make_grad(&cache, 64, 64, 255, 200, 50, 245, 110, 40)),
                CacheRoom::Discord,
                dim22,
                1.0,
            );

            for i in 0..6 {
                let p_url = format!("https://media.tenor.com/proof{i}AAAAe/clip-{i}.png");
                s.discord.chat.picker.gifs.push(DiscordGif {
                    id: format!("g-{i}"),
                    title: Some(format!("Clip {i}")),
                    url: format!("https://tenor.com/view/clip-{i}"),
                    src: format!("https://media.tenor.com/proof{i}AAAPo/clip-{i}.mp4"),
                    gif_src: None,
                    preview: None,
                    width: 320,
                    height: 200,
                });
                let c0 = ((i * 41 + 40) % 210) as u8;
                let c1 = ((i * 67 + 90) % 210) as u8;
                s.images.borrow_mut().insert(
                    format!(
                        "rem:{}@{dim190:.0}",
                        exo_rpc::remote_art::canonical_cache_key(&p_url)
                    ),
                    Some(make_grad(&cache, 160, 100, c0, 90, 180, 180, c1, 110)),
                    CacheRoom::Discord,
                    dim190,
                    1.0,
                );
            }
            s.image_cache = Some(cache);

            s.discord
                .chat
                .picker
                .sticker_lottie_json
                .insert("lottie-proof".into(), Some(lottie_wumpus.into()));
            s.discord.chat.picker.open_for_composer = true;
            s.discord.chat.picker.tab = ExpressionTab::Gif;

            let msg = DiscordMessage {
                id: "msg-proof-1".into(),
                channel_id: "dm-proof".into(),
                author: DiscordUser {
                    id: "42".into(),
                    username: "ada".into(),
                    global_name: Some("Ada".into()),
                    avatar: None,
                    bot: false,
                },
                content: "Look at this GIF <:spark:555111>".into(),
                embeds: vec![DiscordEmbed {
                    kind: Some("gifv".into()),
                    title: Some("Wave".into()),
                    url: Some("https://tenor.com/view/wave-1".into()),
                    video: Some(DiscordEmbedMedia {
                        url: Some("https://media.tenor.com/okAAAPo/wave.mp4".into()),
                        proxy_url: None,
                        width: Some(320),
                        height: Some(200),
                    }),
                    thumbnail: Some(DiscordEmbedMedia {
                        url: Some("https://media.tenor.com/okAAAAe/wave.png".into()),
                        proxy_url: Some("https://images-ext-1.discordapp.net/external/ok/https/media.tenor.com/okAAAAe/wave.png".into()),
                        width: Some(320),
                        height: Some(200),
                    }),
                    ..Default::default()
                }],
                attachments: vec![DiscordAttachment {
                    id: "att-fail-1".into(),
                    filename: "broken.gif".into(),
                    url: att_fail.into(),
                    proxy_url: Some(att_fail.into()),
                    content_type: Some("image/gif".into()),
                    width: Some(260),
                    height: Some(150),
                    ..Default::default()
                }],
                sticker_items: vec![DiscordStickerItem {
                    id: "lottie-proof".into(),
                    name: "Wumpus".into(),
                    format_type: 3,
                }],
                ..Default::default()
            };
            s.discord
                .chat
                .messages_by_channel
                .insert("dm-proof".into(), vec![msg]);

            let text_sys =
                rune::text::TextSystem::for_window(exo_kit::FONTS, exo_kit::FONT_FAMILIES);
            let mut rt = rune::Runtime::with_text(
                s,
                |st: &AppState, _cx| {
                    el().w_full()
                        .h_full()
                        .fill(BG)
                        .child(crate::discord_chat::timeline_and_composer(
                            st,
                            "dm-proof",
                            "Message Ada".into(),
                            "Ada".into(),
                            "Direct message".into(),
                            true,
                            1.0,
                        ))
                        .children(expression_picker_popover(st, 1.0))
                },
                (w as f32, h as f32),
                rune::Env::new(true, 1.0),
                text_sys,
            );
            exo_kit::proof::as_window(&mut rt);
            rt.frame(0.0);
            rt.frame(1.0 / 60.0);
            rt.settle_all();
            rt.frame(2.0 / 60.0);
            renderer.set_srgb_blend(rt.srgb_blend());
            renderer.set_fade_stops(rt.fade_stops());
            renderer.set_max_backdrop_blurs(rt.max_backdrop_blurs());
            renderer.set_liquid_glass(rt.liquid_glass_frame());
            renderer.upload_images(&gpu.device, &gpu.queue, &mut rt.images);
            renderer.prepare(
                &gpu.device,
                &gpu.queue,
                &mut rt.text.atlas,
                &rt.instances,
                (w, h),
            );
            let target = Offscreen::with_format(&gpu.device, w, h, renderer.format());
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            renderer.draw(&mut enc, &target.view, rt.clear_color());
            target.copy(&mut enc);
            gpu.queue.submit([enc.finish()]);
            let rgba = target.read(&gpu.device);
            let out_path = out_dir.join(format!("discord-gifs-picker-{tag}.png"));
            image::save_buffer(&out_path, &rgba, w, h, image::ColorType::Rgba8)
                .expect("save proof png");
        }
    }

    #[test]
    fn unicode_emoji_reaction_labels_cover_full_standard_emoji_set() {
        use exo_rpc::{DiscordMessage, DiscordReaction, DiscordReactionEmoji, DiscordUser};

        for (glyph, expected) in [
            ("🦶", "Foot"),
            ("🦶🏿", "Foot"),
            ("🐟", "Fish"),
            ("🥀", "Wilted flower"),
            ("🔋", "Battery"),
            ("🍕", "Pizza"),
            ("🌋", "Volcano"),
            ("🦖", "T rex"),
            ("🧠", "Brain"),
            ("🪐", "Ringed planet"),
            ("🐦\u{200d}🔥", "Phoenix"),
            ("🇨", "Regional indicator C"),
            ("🇺🇸", "Flag: United States"),
            ("1️⃣", "Keycap 1"),
        ] {
            assert_eq!(
                unicode_emoji_readable_name(glyph).as_deref(),
                Some(expected),
                "unexpected readable name for {glyph}"
            );
        }

        for &(_, items) in UNICODE_EMOJI_GROUPS {
            for &(_, glyph) in items {
                let name = unicode_emoji_readable_name(glyph)
                    .unwrap_or_else(|| panic!("missing readable name for picker glyph {glyph}"));
                assert_ne!(name, "Emoji", "picker glyph {glyph} fell back to Emoji");
            }
        }

        let make_rx = |glyph: &str, count: i32| DiscordReaction {
            emoji: DiscordReactionEmoji {
                id: None,
                name: Some(glyph.into()),
                animated: false,
            },
            count,
            me: false,
            me_burst: false,
            count_details: None,
            burst_colors: Vec::new(),
        };
        let mut s = AppState::with_demo_games();
        s.settings.reduce_motion = true;
        s.discord.status.state = "ready".into();
        s.switch_room(crate::state::Room::Discord);
        s.open_discord_guild("g-exo");
        s.open_discord_channel("ch-rx-names");
        s.discord.chat.messages_by_channel.insert(
            "ch-rx-names".into(),
            vec![DiscordMessage {
                id: "m-rx-names".into(),
                channel_id: "ch-rx-names".into(),
                author: DiscordUser {
                    id: "1001".into(),
                    username: "tester".into(),
                    global_name: Some("Tester".into()),
                    ..Default::default()
                },
                content: "Reaction accessibility check".into(),
                timestamp: "2026-04-02T15:00:00Z".into(),
                reactions: vec![
                    make_rx("🦶", 3),
                    make_rx("🐟", 2),
                    make_rx("🥀", 5),
                    make_rx("🔋", 1),
                ],
                ..Default::default()
            }],
        );

        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| {
                el().w_full()
                    .h_full()
                    .child(crate::discord_chat::timeline_and_composer(
                        st,
                        "ch-rx-names",
                        "Message".into(),
                        "rx".into(),
                        "".into(),
                        true,
                        1.0,
                    ))
            },
            (920.0, 600.0),
            rune::Env::new(true, 1.0),
        );
        rt.set_system_reduced_motion(true);
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(1.0 / 60.0);

        let tree = rt.accessibility_tree();
        for expected in [
            "Foot, 3 reactions",
            "Fish, 2 reactions",
            "Wilted flower, 5 reactions",
            "Battery, 1 reaction",
        ] {
            assert!(
                tree.nodes.iter().any(|(_, n)| {
                    n.role() == rune::accesskit::Role::Button && n.label() == Some(expected)
                }),
                "missing reaction button with accessible label {expected:?}"
            );
        }
    }

    fn picker_scene(w: f32, h: f32) -> AppState {
        let mut s = AppState::default();
        s.chrome.top_bar_width = w;
        s.chrome.window_height = h;
        s.settings.reduce_motion = true;
        s.discord.chat.picker.open_for_composer = true;
        s.discord.chat.picker.emoji_frequent = vec![
            "joy".to_string(),
            "tada".to_string(),
            "grinning".to_string(),
        ];
        s
    }

    fn picker_rt(s: AppState, w: f32, h: f32) -> rune::Runtime<AppState> {
        let mut rt = rune::Runtime::new(
            s,
            |st: &AppState, _cx| {
                el().w_full()
                    .h_full()
                    .fill(BG)
                    .children(expression_picker_popover(st, 1.0))
            },
            (w, h),
            rune::Env::new(true, 1.0),
        );
        rt.set_system_reduced_motion(true);
        for step in 0..4 {
            rt.frame(f64::from(step) / 60.0);
            rt.settle_all();
        }
        rt
    }

    #[test]
    fn the_picker_leads_with_frequently_used_behind_a_vertical_category_strip() {
        for (w, h) in [(1920.0f32, 1080.0f32), (2560.0, 1440.0)] {
            let tag = format!("{w}x{h}");
            let rt = picker_rt(picker_scene(w, h), w, h);

            let (picker, _) = rt
                .presented("dc-expr-picker")
                .unwrap_or_else(|| panic!("{tag}: the picker"));
            assert!(
                (picker[2] - 498.0).abs() <= 0.5,
                "{tag}: the picker is {} wide, not Phoenix's 498",
                picker[2]
            );

            let (rail, _) = rt
                .presented("dc-exp-rail")
                .unwrap_or_else(|| panic!("{tag}: the emoji category strip is missing"));
            assert!(
                (rail[2] - 48.0).abs() <= 1.0,
                "{tag}: the rail is {} wide, not Phoenix's 48 px strip",
                rail[2]
            );
            for key in [
                "dc-exp-rail-frequent",
                "dc-exp-rail-favorites",
                "dc-exp-rail-o-0",
            ] {
                let (button, _) = rt
                    .presented(key)
                    .unwrap_or_else(|| panic!("{tag}: {key} is missing from the strip"));
                assert!(
                    (button[2] - 36.0).abs() <= 0.5 && (button[3] - 36.0).abs() <= 0.5,
                    "{tag}: {key} is {}x{}, not 36x36",
                    button[2],
                    button[3]
                );
                assert!(
                    button[0] >= rail[0] - 0.5,
                    "{tag}: {key} sits left of the strip: {button:?} strip {rail:?}"
                );
            }

            let (frequent, _) = rt
                .presented("dc-erow-hdr-freq")
                .unwrap_or_else(|| panic!("{tag}: the Frequently used heading is missing"));
            let (first_group, _) = rt
                .presented("dc-erow-hdr-u-0")
                .unwrap_or_else(|| panic!("{tag}: the first unicode group heading is missing"));
            assert!(
                frequent[1] < first_group[1],
                "{tag}: Frequently used ({}) must come before the groups ({})",
                frequent[1],
                first_group[1]
            );

            let (tile, _) = rt
                .presented("dc-uem-freq-face_with_tears_of_joy")
                .unwrap_or_else(|| panic!("{tag}: a frequently used tile is missing"));
            assert!(
                (tile[2] - EMOJI_CELL).abs() <= 0.5 && (tile[3] - EMOJI_CELL).abs() <= 0.5,
                "{tag}: a frequent tile is {}x{}, not {EMOJI_CELL}",
                tile[2],
                tile[3]
            );
            assert!(
                tile[1] >= frequent[1] - 0.5 && tile[1] <= first_group[1],
                "{tag}: the frequent tile belongs under its heading: tile {tile:?} heading {frequent:?}"
            );

            let (grid, _) = rt
                .presented("dc-exp-grid")
                .unwrap_or_else(|| panic!("{tag}: the emoji grid is missing"));
            let rows = grid[3] / EMOJI_CELL;
            assert!(
                (rows - rows.round()).abs() < 0.02,
                "{tag}: the grid is {} tall, not a whole number of {EMOJI_CELL} px cells",
                grid[3]
            );
        }
    }

    #[test]
    fn the_category_strip_filters_the_grid_and_toggles_off() {
        let rt = picker_rt(picker_scene(2560.0, 1440.0), 2560.0, 1440.0);
        let (rail, _) = rt.presented("dc-exp-rail").expect("the rail");
        let (button, _) = rt.presented("dc-exp-rail-o-3").expect("the travel group");
        assert!(
            button[0] >= rail[0] - 0.5,
            "the travel button is inside the strip"
        );

        let mut rt = rt;
        rt.update(|s, _| s.discord.chat.picker.emoji_rail = Some("o-3".into()));
        for step in 0..3 {
            rt.frame(f64::from(step) / 60.0);
            rt.settle_all();
        }
        assert!(
            rt.presented("dc-erow-hdr-freq").is_none(),
            "filtering to one group hides the frequent section"
        );
        let (grid, _) = rt.presented("dc-exp-grid").expect("the grid");
        let (header, _) = rt
            .presented("dc-erow-hdr-u-3")
            .expect("the travel group heading stays");
        assert!(
            (header[1] - grid[1]).abs() <= 1.0,
            "the filtered grid starts at its first row: header {} grid {}",
            header[1],
            grid[1]
        );

        let (frequent_rail, _) = rt
            .presented("dc-exp-rail-frequent")
            .expect("the frequently used rail button");
        let point = (
            frequent_rail[0] + frequent_rail[2] * 0.5,
            frequent_rail[1] + frequent_rail[3] * 0.5,
        );
        rt.pointer_move(point.0, point.1);
        rt.pointer_down(point.0, point.1);
        rt.pointer_up(point.0, point.1);
        for step in 0..4 {
            rt.frame(f64::from(step) / 60.0);
            rt.settle_all();
        }
        assert_eq!(
            rt.state.discord.chat.picker.emoji_rail.as_deref(),
            Some("frequent"),
            "the rail button switches the grid to the frequently used section"
        );
        assert!(
            rt.presented("dc-erow-hdr-freq").is_some(),
            "the frequently used section carries its heading"
        );
        assert!(
            rt.presented("dc-erow-hdr-u-3").is_none(),
            "the travel group is filtered out while frequently used is selected"
        );
    }

    #[test]
    fn the_emoji_picker_clamps_inside_every_window_and_re_columns_with_its_width() {
        use crate::menus::fit::{CASES, assert_fits};
        for &(w, h, scale) in CASES {
            let wf = w as f32;
            let hf = h as f32;
            let s = picker_scene(wf / scale, hf / scale);
            let mut rt = rune::Runtime::new(
                s,
                |st: &AppState, _cx| {
                    el().w_full()
                        .h_full()
                        .fill(BG)
                        .children(expression_picker_popover(st, 1.0))
                },
                (wf, hf),
                rune::Env::new(true, scale),
            );
            rt.set_system_reduced_motion(true);
            for step in 0..4 {
                rt.frame(f64::from(step) / 60.0);
                rt.settle_all();
            }
            assert_fits(&rt, "dc-expr-picker", w, h, scale);

            let (body, _) = rt
                .presented("dc-exp-scroll")
                .unwrap_or_else(|| panic!("{w}x{h} @{scale}: the grid body is missing"));
            let (picker, _) = rt
                .presented("dc-expr-picker")
                .unwrap_or_else(|| panic!("{w}x{h} @{scale}: the picker is missing"));
            assert!(
                body[0] >= picker[0] && body[0] + body[2] <= picker[0] + picker[2],
                "{w}x{h} @{scale}: the grid body sits outside the picker"
            );
            let all: Vec<[f32; 4]> = rt
                .elements()
                .into_iter()
                .filter(|e| {
                    e.key
                        .as_deref()
                        .is_some_and(|k| k.starts_with("dc-uem-") || k.starts_with("dc-cem-"))
                })
                .map(|e| e.rect)
                .collect();
            let grid_w = rt
                .elements()
                .into_iter()
                .find(|e| {
                    e.key
                        .as_deref()
                        .is_some_and(|k| k.starts_with("dc-erow-u-"))
                })
                .map(|e| e.rect[2])
                .unwrap_or(body[2]);
            let expected = ((grid_w / EMOJI_CELL).floor() as usize).clamp(4, 12);
            let mut per_row: std::collections::BTreeMap<i32, usize> =
                std::collections::BTreeMap::new();
            for tile in &all {
                *per_row.entry(tile[1].round() as i32).or_insert(0) += 1;
            }
            let full = per_row.values().copied().filter(|n| *n >= 4).max();
            if let Some(cols) = full {
                assert_eq!(
                    cols, expected,
                    "{w}x{h} @{scale}: {cols} emoji columns, but {expected} fit in {body:?}"
                );
            }
            assert!(
                !all.is_empty(),
                "{w}x{h} @{scale}: the grid draws no emoji at all (body {body:?})"
            );
        }
    }

    #[test]
    fn picks_from_the_frequent_section_land_in_the_composer() {
        let mut rt = picker_rt(picker_scene(2560.0, 1440.0), 2560.0, 1440.0);
        let (tile, _) = rt.presented("dc-uem-freq-tada").expect("a frequent tile");
        rt.pointer_move(tile[0] + tile[2] * 0.5, tile[1] + tile[3] * 0.5);
        rt.pointer_down(tile[0] + tile[2] * 0.5, tile[1] + tile[3] * 0.5);
        rt.pointer_up(tile[0] + tile[2] * 0.5, tile[1] + tile[3] * 0.5);
        for step in 0..3 {
            rt.frame(f64::from(step) / 60.0);
        }
        assert!(
            rt.state.discord.chat.composer.text.contains('\u{1F389}'),
            "tapping a frequent emoji writes it into the composer: {:?}",
            rt.state.discord.chat.composer.text
        );
        assert!(
            !rt.state.discord.chat.picker.open_for_composer,
            "picking an emoji closes the picker"
        );
    }

    #[test]
    #[ignore = "writes GPU proof PNGs to EXO_PROOF_DIR when requested"]
    fn render_discord_picker_proof() {
        std::thread::Builder::new()
            .name("discord-picker-proof".into())
            .stack_size(256 * 1024 * 1024)
            .spawn(render_discord_picker_proof_inner)
            .expect("spawn proof thread")
            .join()
            .expect("proof thread panicked");
    }

    fn render_discord_picker_proof_inner() {
        let Ok(out_dir) = std::env::var("EXO_PROOF_DIR") else {
            return;
        };
        let out_dir = std::path::PathBuf::from(out_dir);
        std::fs::create_dir_all(&out_dir).expect("create EXO_PROOF_DIR");
        let mut proof = exo_kit::proof::Proof::new();
        for (w, h, tag) in [
            (1920u32, 1080u32, "1920x1080"),
            (2560u32, 1440u32, "2560x1440"),
        ] {
            let mut rt = exo_kit::proof::Proof::runtime(
                picker_scene(w as f32, h as f32),
                |st: &AppState, _cx| {
                    el().w_full()
                        .h_full()
                        .fill(BG)
                        .children(expression_picker_popover(st, 1.0))
                },
                (w as f32, h as f32),
                1.0,
            );
            rt.set_system_reduced_motion(true);
            for step in 0..4 {
                rt.frame(f64::from(step) / 60.0);
                rt.settle_all();
            }
            proof.save(
                &mut rt,
                (w, h),
                &out_dir.join(format!("discord-emoji-picker-{tag}.png")),
            );
        }
    }
}
