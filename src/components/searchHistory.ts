import type { SearchRecipe } from './useSearchDraft';

type History = { recent: SearchRecipe[]; trail: SearchRecipe[]; cursor: number };
export type Visit = { recipe: SearchRecipe; position?: number };
export const emptyHistory: History = { recent: [], trail: [], cursor: -1 };
const LIMIT = 10;

// The trail supports branching after Back. A separate most-recent list keeps
// earlier branches reachable. Both reference the same session-only recipes.
export function rememberSearch(history: History, visit: Visit): History {
  const { recent, trail, cursor } = history;
  let recipe = visit.recipe;
  if (!recent.includes(recipe)) {
    const key = JSON.stringify(recipe);
    recipe = recent.find(item => item.text === recipe.text && JSON.stringify(item) === key) ?? recipe;
  }
  const latest = [recipe, ...recent.filter(item => item !== recipe)].slice(0, LIMIT);
  if (visit.position !== undefined || recipe === trail[cursor]) {
    return { recent: latest, trail, cursor: visit.position ?? cursor };
  }
  const next = [...trail.slice(0, cursor + 1), recipe].slice(-LIMIT).filter(item => latest.includes(item));
  return { recent: latest, trail: next, cursor: next.length - 1 };
}

export type HistoryControls = {
  recent: SearchRecipe[];
  back?: Visit;
  forward?: Visit;
  disabled: boolean;
  clear: () => void;
  rerun: (visit: Visit) => void;
};
