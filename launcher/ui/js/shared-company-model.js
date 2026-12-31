// What the pages of a company with several players work out by themselves.

/** The roles a member with this role may give. */
export const roleChoices = (mine) => (mine === 'director' ? ['director', 'dispatcher', 'workshop', 'driver', 'trainee'] : []);

const LETTERS = 'abcdefghjkmnpqrstuvwxyz23456789';

/** An invitation nobody can guess (about 79 bits). */
export function newCode(random = (bytes) => crypto.getRandomValues(bytes)) {
  let code = '';
  while (code.length < 16) {
    for (const b of random(new Uint8Array(32))) if (b < 248 && code.length < 16) code += LETTERS[b % 31];
  }
  return code;
}
