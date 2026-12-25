import { buffer } from "node:stream/consumers";
import { expect, type Page } from "@playwright/test";
import { ownerRows, projects } from "./owner-database";
import { ownerSandbox, restrictToOwner, test } from "./owner-session";
import { clipFile, download, importClip } from "./projects-owner-files";
import { enroll } from "./projects-passkey";

async function joinWorkshop(admin: Page, member: Page) {
  const invite = await admin.request.post("/api/people/invites");
  expect(invite.status()).toBe(201);
  const code: unknown = (await invite.json()).code;
  if (typeof code !== "string") throw new Error("Missing workshop invite");
  await member.goto("/library");
  await member.getByText("Have an invite code?").click();
  await enroll(member, "Join", "Grace", code);
  await expect(member).toHaveURL("/library");
  expect(await (await member.request.get("/api/session/permissions")).json()).toMatchObject({ role: "member" });
}

interface OriginalLink {
  readonly href: string;
  readonly project: string;
  readonly revision: string;
}

async function originalLink(page: Page): Promise<OriginalLink> {
  const link = page.getByRole("link", { name: "Download original", exact: true });
  const href = await link.getAttribute("href");
  const match = /^\/api\/projects\/library\/([^/]+)\/revisions\/([^/]+)\/original$/.exec(href ?? "");
  if (!href || !match?.[1] || !match[2]) throw new Error("Expected a project and revision in the original link");
  return { href, project: match[1], revision: match[2] };
}

async function revisePrivateFile(admin: Page, member: Page, original: OriginalLink) {
  await admin.goto(member.url());
  await expect(admin.getByRole("alert")).toHaveAttribute("data-error", "project_not_found");
  await expect(admin.getByRole("link", { name: "Download original" })).toHaveCount(0);
  expect((await admin.request.get(original.href)).status()).toBe(404);

  const file = clipFile("refit.3mf");
  const files = `/api/projects/library/${original.project}/files`;
  const save = {
    headers: { "X-Prism3D-Upload": "1" },
    multipart: { save_id: "29891503-91ff-4d4b-ad9b-0623ebdb969f", parent_revision_id: original.revision, file },
  };
  // Only the signed-in profile changes. A workshop Admin is not a project writer.
  expect((await admin.request.post(files, save)).status()).toBe(404);
  const saved = await member.request.post(files, save);
  expect(saved.status()).toBe(201);
  const { file_id, revision_id } = await saved.json();
  if (typeof file_id !== "string" || typeof revision_id !== "string") throw new Error("Missing saved revision IDs");
  const replay = await member.request.post(files, save);
  expect(replay.status()).toBe(200);
  expect(await replay.json()).toEqual({ file_id, revision_id });
  return { file, fileId: file_id, revision: revision_id };
}

test("a Member can revise a private import and retry; a workshop Admin cannot read or edit it", async ({
  browser,
  page,
}) => {
  const member = await browser.newPage({ baseURL: ownerSandbox().baseURL, storageState: { cookies: [], origins: [] } });
  try {
    await restrictToOwner(member.context());
    await joinWorkshop(page, member);
    const first = await importClip(member, "fit.3mf", "Private jig");
    const original = await originalLink(member);
    const second = await revisePrivateFile(page, member, original);

    await member.reload();
    await expect(member).toHaveURL(`/library/${original.project}`);
    const initial = await download(member, "Download original");
    expect(new URL(initial.url()).pathname).toBe(original.href);
    expect(await buffer(await initial.createReadStream())).toEqual(first.buffer);
    const revised = await download(member, "Download refit.3mf, revision 2");
    expect(new URL(revised.url()).pathname).toBe(
      `/api/projects/library/${original.project}/revisions/${second.revision}/original`,
    );
    expect(await buffer(await revised.createReadStream())).toEqual(second.file.buffer);

    // Neither a working Host nor a Storage receipt proves where Projects wrote this history.
    const rows = ownerRows(
      projects,
      (uuid) => `select ${uuid("p.id")} as project, ${uuid("f.id")} as file,
        ${uuid("r.id")} as revision, ${uuid("r.parent_revision_id")} as parent, r.revision_number
        from projects p join project_files f on f.project_id = p.id
        join project_file_revisions r on r.file_id = f.id
        where p.title = 'Private jig' and r.parent_revision_id is not null`,
    );
    expect(rows).toEqual([
      {
        project: original.project.replaceAll("-", ""),
        file: second.fileId.replaceAll("-", ""),
        revision: second.revision.replaceAll("-", ""),
        parent: original.revision.replaceAll("-", ""),
        revision_number: 2,
      },
    ]);
    console.log(`Verified Projects on ${process.env["PRISM3D_E2E_ENGINE"]}`);
  } finally {
    await member.close();
  }
});
