mod ai_view;
mod domain;
mod page_view;
mod service;
mod store;
#[cfg(test)]
mod tests;

pub use ai_view::{
    character_json, character_state, claim_json, claim_response, read_character_value,
    revalidation_json,
};
pub use domain::{ClaimInput, SourceInput, evaluate_character, evaluate_claim, field_label};
pub use page_view::characters_page_view;
pub use service::{
    NewClaim, add_character_alias, add_character_claim, create_character, edit_character_claim,
    merge_characters, remove_character, remove_character_alias, remove_character_claim,
    rename_character, revalidate_sources, set_character_field,
};
pub use store::{all_characters, all_claims, load_character_record, load_claim_for_story};
