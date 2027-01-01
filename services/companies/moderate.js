// What the people who run the service do about a company or a member that was reported to them.

import { Refused, sha256 } from "./logic.js";

/** `member`, `bus`, `duty` or `note` stands for one in it, neither for the company itself. Null: nothing is left of the company. */
export function moderate(company, { do: what, member, bus, duty, note }, number) {
  const person = [...company.members, ...company.waiting].find((m) => m.id === member);
  if (member !== undefined && !person) throw new Refused(404, "This person is not in the company");
  const coach = company.firm.buses?.find((b) => b.id === bus), record = Object.hasOwn(company.records ?? {}, bus) && company.records[bus];
  if (bus !== undefined && (person || what !== "rename" || !(coach || record))) throw new Refused(404, "This bus is not in the company");
  if (note !== undefined) {
    const books = [company, ...Object.values(company.records ?? {})];
    if (person || bus !== undefined || duty !== undefined || what !== "remove" || !books.some((b) => b.notes?.some((n) => n.id === note))) throw new Refused(404, "This message is not in the company");
    for (const b of books) if (b.notes) b.notes = b.notes.filter((n) => n.id !== note);
    return company;
  }
  if (duty !== undefined) {
    if (person || bus !== undefined || what !== "remove" || !company.board.some((d) => d.id === duty)) throw new Refused(404, "This shift is not on the board");
    company.board = company.board.filter((d) => d.id !== duty);
    return company;
  }
  if (what === "rename") {
    if (person) person.name = `Driver ${number}`;
    else if (bus !== undefined) {
      if (record) Object.assign(record, { number: "", plate: "" });
      if (coach) {
        const file = (coach.model.bus ?? "").toLowerCase(), alike = (x) => x === coach || (!!file && x.model.bus?.toLowerCase() === file);
        for (const x of [...company.firm.buses, ...(company.firm.market ?? [])].filter(alike)) Object.assign(x.model, { name: "Bus", maker: "", link: "" });
        // (the next office of the week would bring them back)
        if (file) company.unnamed = [...new Set([...(company.unnamed ?? []), file])];
      }
    } else {
      Object.assign(company, { name: `Company ${number}`, about: "", logo: "", logo_no: (company.logo_no ?? 0) + 1 });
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
