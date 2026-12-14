import { open, test } from "nsh/test";

test("a Rust view's test id follows its prop: found, gone, found again, renamed", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:first");
  await app.press("id:clear");
  await app.waitFor("id:first", { state: "gone" });
  await app.press("id:restore");
  await app.waitFor("id:again");
  await app.press("id:rename");
  await app.waitFor("id:renamed");
  await app.waitFor("id:again", { state: "gone" });
});
