// What the people who run the service do about a company or a member that was reported to them.

import { Refused, sha256 } from "./logic.js";

/** `member` stands for one person in it, none for the company itself. Null: nothing is left of the company. */
export function moderate(company, { do: what, member }, number) {
  const person = member && [...company.members, ...company.waiting].find((m) => m.id === member);
  if (member && !person) throw new Refused(404, "This person is not in the company");
  if (what === "rename") {
    if (person) person.name = `Driver ${number}`;
    else {
      company.name = `Company ${number}`;
      company.firm.depots.forEach((d, n) => { d.name = `Depot ${n + 1}`; });
    }
    return company;
  }
  if (what !== "remove") throw new Refused(400, "This order cannot be read");
  if (!person) return null;
  for (const list of ["members", "waiting"]) company[list] = company[list].filter((m) => m !== person);
  company.invitation = "";
  const { members } = company;
  // (a company is never without a director)
  if (members.length && !members.some((m) => m.role === "director")) (members.find((m) => m.role === "dispatcher") ?? members[0]).role = "director";
  return members.length ? company : null;
}

const same = async (a, b) => (await sha256(`${a}|compared`)) === (await sha256(`${b}|compared`));

/** Nobody while the service has no such secret. */
export const mayModerate = async (headers, token) => !!token && same(headers.get("Authorization") ?? "", `Bearer ${token}`);
