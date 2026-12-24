// The driver's characters: what they are and their avatars, in the order of the pictures in
// characters.webp (cut from it by their places). The game's list is
// crates/omsi-scene/src/driver/character.rs, whose test holds this one to it.

const GROUPS = [
  ['Man', 'Male_Adult_01 Male_Adult_02 Male_Adult_03 Male_Adult_04 Male_Adult_05 Male_Adult_06 Male_Adult_07 Male_Adult_08 Male_Adult_09 Male_Adult_10 Male_Adult_11 Male_Adult_12 Male_Adult_13 Male_Adult_14 Male_Adult_15 Male_Adult_16 Male_Adult_17 Male_Adult_18 Male_Adult_19 Male_Adult_20 Male_Adult_21'],
  ['Woman', 'Female_Adult_01 Female_Adult_02 Female_Adult_03 Female_Adult_04 Female_Adult_05 Female_Adult_06 Female_Adult_07 Female_Adult_08 Female_Adult_09 Female_Adult_10 Female_Adult_11 Female_Adult_12 Female_Adult_13 Female_Adult_14 Female_Adult_15 Female_Adult_16 Female_Adult_17 Female_Party_01 Female_Party_02'],
  ['Businessman', 'Business_Male_01 Business_Male_02 Business_Male_03 Business_Male_04 Business_Male_05 Business_Male_06 Business_Male_07'],
  ['Businesswoman', 'Business_Female_01 Business_Female_02 Business_Female_03 Business_Female_04'],
  ['Pilot', 'Pilot_Male_01 Pilot_Male_02 Pilot_Male_03 Pilot_Female_01 Pilot_Female_02'],
  ['Police officer', 'Police_Male_01 Police_Male_03 Police_Male_04 Police_Male_05 Police_Male_06 Police_Male_07'],
  ['Security guard', 'Security_Male_01 Security_Female_01'],
  ['Medical staff', 'Medical_Male_01 Medical_Male_02 Medical_Male_03 Medical_Female_01 Medical_Female_02 Medical_Female_03'],
  ['Construction worker', 'Construction_Male_01 Construction_Male_02 Construction_Male_03 Construction_Male_04 Construction_Male_05 Construction_Male_06 Construction_Male_07 Construction_Male_08 Construction_Female_01'],
  ['Athlete', 'Sports_Male_02 Sports_Male_03 Sports_Male_04 Sports_Female_02'],
  ['Courier', 'Delivery_Male_01'],
  ['Gardener', 'Gardener_Male_01'],
  ['Lumberjack', 'Wood_Male_01'],
  ['Chef', 'Chef_Female_01'],
];

/** How many pictures stand side by side in characters.webp. */
export const SHEET_COLUMNS = 12;

/** Every character: its id, what it is, which one of those (from 1), its place in the sheet. */
export const CHARACTERS = GROUPS.flatMap(([what, ids]) => ids.split(' ').map((id, k) => ({ id, what, n: k + 1 })))
  .map((c, at) => ({ ...c, column: at % SHEET_COLUMNS, row: Math.floor(at / SHEET_COLUMNS) }));

export const SHEET_ROWS = Math.ceil(CHARACTERS.length / SHEET_COLUMNS);
