import { describe, expect, it } from "vitest";
import { buildDelete, buildInsert, buildSelect, buildUpdate, sqlLiteral } from "./db-sql";

const columns = ["id", "name", "note"];
const row = [
  { text: "1", kind: "int" },
  { text: "O'Reilly", kind: "text" },
  { text: null, kind: "null" },
];

describe("database SQL generation", () => {
  it("quotes identifiers per engine", () => {
    expect(sqlLiteral("mysql", { text: "x", kind: "text" })).toBe("'x'");
    expect(sqlLiteral("sqlite", { text: "x", kind: "text" })).toBe("'x'");
    expect(sqlLiteral("mysql", { text: null, kind: "null" })).toBe("NULL");
    expect(sqlLiteral("mysql", { text: "4142", kind: "bytes" })).toBe("X'4142'");
  });

  it("builds INSERT statements", () => {
    expect(buildInsert("mysql", "shop", "users", columns, row)).toBe(
      "INSERT INTO `shop`.`users` (`id`, `name`, `note`) VALUES (1, 'O''Reilly', NULL);",
    );
  });

  it("builds UPDATE and DELETE using primary keys", () => {
    expect(buildUpdate("mysql", "shop", "users", columns, row, ["id"])).toBe(
      "UPDATE `shop`.`users` SET `name` = 'O''Reilly', `note` = NULL WHERE `id` = 1;",
    );
    expect(buildDelete("sqlite", undefined, "users", columns, row, ["id"])).toBe(
      'DELETE FROM "users" WHERE "id" = 1;',
    );
    expect(buildSelect("mysql", undefined, "users", columns, row, ["id"])).toBe(
      "SELECT * FROM `users` WHERE `id` = 1;",
    );
  });

  it("refuses to generate UPDATE/DELETE without a primary key", () => {
    expect(buildUpdate("mysql", "shop", "users", columns, row, [])).toBeNull();
    expect(buildDelete("mysql", "shop", "users", columns, row, [])).toBeNull();
  });
});
