// What the people who run the service do about a company or a member that was reported to them.

import { Refused, sha256 } from "./logic.js";

/** `member` or `bus` stands for one in it, neither for the company itself. Null: nothing is left of the company. */
export function moderate(company, { do: what, member, bus }, number) {
  const person = [...company.members, ...company.waiting].find((m) => m.id === member);
  if (member !== undefined && !person) throw new Refused(404, "This person is not in the company");
  if (bus !== undefined && (person || what !== "rename" || !Object.hasOwn(company.records ?? {}, bus))) throw new Refused(404, "This bus has no number or plate");
  if (what === "rename") {
    if (person) person.name = `Driver ${number}`;
    else if (bus !== undefined) Object.assign(company.records[bus], { number: "", plate: "" });
    else {
      company.name = `Company ${number}`;
      company.firm.depots.forEach((d, n) => { d.name = `Depot ${n + 1}`; });
    }
    return company;
  }
  if (what === "close" && !person) return null;
  if (what !== "remove" || !person) throw new Refused(400, "This order cannot be read");
  for (const list of ["members", "waiting"]) company[list] = company[list].filter((m) => m !== person);
  company.invitation = "";
  company.board = company.board.filter((d) => d.member !== person.id || !["reserved", "driving"].includes(d.state));
  const { members } = company;
  // (a company is never without a director)
  if (members.length && !members.some((m) => m.role === "director")) (members.find((m) => m.role === "dispatcher") ?? members[0]).role = "director";
  return members.length ? company : null;
}

const same = async (a, b) => (await sha256(`${a}|compared`)) === (await sha256(`${b}|compared`));

/** Nobody while the service has no such secret. */
export const mayModerate = async (headers, token) => !!token && same(headers.get("Authorization") ?? "", `Bearer ${token}`);
