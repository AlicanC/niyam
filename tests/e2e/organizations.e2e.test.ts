import { NotPermittedError, type Platform } from "@niyam/core";
import { addMember, createOrganization } from "@supernova/accounts-v1";
import {
  Organization,
  OrganizationMember,
  Release,
  User,
  UserOrganization,
} from "@supernova/core-v1";
import { publishPost } from "@supernova/news-v1";
import { createSupernova } from "@supernova/platform-v1";

const jc = User.refTo("jc");
const ana = User.refTo("ana");
const mallory = User.refTo("mallory");
const starnova = Organization.refTo("starnova");
const asStarnova = (user: typeof jc) => ({ principal: { actor: starnova, via: [user] } });

describe("organization members", () => {
  let platform: Platform;

  beforeEach(async () => {
    ({ platform } = createSupernova());
    await platform.perform(
      createOrganization,
      { slug: "starnova", name: "Starnova" },
      { principal: { actor: jc } },
    );
  });

  it("makes the creator the owner", () => {
    expect(platform.related(OrganizationMember, starnova, jc)).toEqual({ role: "owner" });
    expect(platform.edges(OrganizationMember, { to: jc }).map((e) => e.from)).toEqual([starnova]);
  });

  it("lists a user's organizations through the inverse relation", async () => {
    await platform.perform(
      createOrganization,
      { slug: "nebula", name: "Nebula" },
      { principal: { actor: ana } },
    );
    await platform.perform(addMember, { member: ana }, asStarnova(jc));

    expect(
      platform.edges(UserOrganization, { from: ana }).map((e) => [e.to.id, e.data.role]),
    ).toEqual([
      ["nebula", "owner"],
      ["starnova", "member"],
    ]);
    expect(platform.related(UserOrganization, jc, starnova)).toEqual({ role: "owner" });
  });

  it("lets owners add members by typed reference", async () => {
    await platform.perform(addMember, { member: ana, role: "admin" }, asStarnova(jc));

    expect(
      platform.edges(OrganizationMember, { from: starnova }).map((e) => [e.to.id, e.data.role]),
    ).toEqual([
      ["jc", "owner"],
      ["ana", "admin"],
    ]);
  });

  it("serves Launch clients that still send a bare user id", async () => {
    await platform.perform(addMember, { userId: "ana" }, { ...asStarnova(jc), version: 1 });
    expect(platform.related(OrganizationMember, starnova, ana)).toEqual({ role: "member" });
  });

  it("lets new members act as the organization", async () => {
    await expect(
      platform.perform(publishPost, { gameId: "g", title: "Hi", content: "" }, asStarnova(ana)),
    ).rejects.toThrow(NotPermittedError);

    await platform.perform(addMember, { member: ana }, asStarnova(jc));
    await platform.perform(publishPost, { gameId: "g", title: "Hi", content: "" }, asStarnova(ana));
  });

  it("only lets owners and admins manage members", async () => {
    await platform.perform(addMember, { member: ana }, asStarnova(jc));
    await expect(platform.perform(addMember, { member: mallory }, asStarnova(ana))).rejects.toThrow(
      /ana may not manage members of starnova/,
    );
    expect(platform.related(OrganizationMember, starnova, mallory)).toBeUndefined();
  });

  it("is not part of releases before Spring", () => {
    expect(platform.release(Release.Winter).has(OrganizationMember.name)).toBe(false);
    expect(platform.release(Release.Spring).get(OrganizationMember.name)).toBe(1);
  });
});
