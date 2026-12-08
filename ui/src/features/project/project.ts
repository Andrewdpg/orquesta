import type { RowView, Row } from "../../api";

export function projectOf(items: RowView[]): Row[] {
  return items.filter((x): x is Row => "stage" in x);
}
