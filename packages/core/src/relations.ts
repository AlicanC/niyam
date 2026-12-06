import { canonicalJson, type RefValue } from "@niyam/rupa";

/** One edge of a relation, with its data expressed in `version`. */
export interface Edge<From = RefValue<never>, To = RefValue<never>, Data = unknown> {
  readonly relation: string;
  readonly from: From;
  readonly to: To;
  readonly version: number;
  readonly data: Data;
}

interface StoredEdge {
  readonly from: { readonly kind: string; readonly id: unknown };
  readonly to: { readonly kind: string; readonly id: unknown };
  readonly version: number;
  readonly data: unknown;
}

const key = (ref: { readonly kind: string; readonly id: unknown }): string =>
  canonicalJson([ref.kind, ref.id]);

/** In-memory edge storage: one edge per (relation, from, to), indexed both ways. */
export class RelationStore {
  readonly #edges = new Map<string, Map<string, StoredEdge>>();

  get(relation: string, from: StoredEdge["from"], to: StoredEdge["to"]): StoredEdge | undefined {
    return this.#edges.get(relation)?.get(`${key(from)}>${key(to)}`);
  }

  set(relation: string, edge: StoredEdge): void {
    let edges = this.#edges.get(relation);
    if (edges === undefined) {
      edges = new Map();
      this.#edges.set(relation, edges);
    }
    edges.set(`${key(edge.from)}>${key(edge.to)}`, edge);
  }

  delete(relation: string, from: StoredEdge["from"], to: StoredEdge["to"]): boolean {
    return this.#edges.get(relation)?.delete(`${key(from)}>${key(to)}`) ?? false;
  }

  list(
    relation: string,
    query: { readonly from?: StoredEdge["from"]; readonly to?: StoredEdge["to"] },
  ): StoredEdge[] {
    const edges = [...(this.#edges.get(relation)?.values() ?? [])];
    return edges.filter(
      (edge) =>
        (query.from === undefined || key(edge.from) === key(query.from)) &&
        (query.to === undefined || key(edge.to) === key(query.to)),
    );
  }
}
