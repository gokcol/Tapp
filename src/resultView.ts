import type { FileRow } from './components/ResultActions';

type SortedBy = { sort: string; ascending: boolean };
type ResultView = SortedBy & {
  groups: FileRow[][]; // Original batches for exports and stable ties when changing columns.
  sorted: FileRow[];
  visible: FileRow[];  // Aliases sorted unless a result filter is applied.
  filter: string;
};
type Action =
  | { type: 'restore'; view: ResultView }
  | { type: 'clear'; relevance?: boolean }
  | { type: 'append'; rows: FileRow[] }
  | { type: 'sort'; field: string }
  | { type: 'filter'; text: string }
  | { type: 'remove'; path: string };

export const emptyView: ResultView = {
  groups: [], sorted: [], visible: [], filter: '', sort: 'name', ascending: true,
};

const names = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });
function comparator({ sort, ascending }: SortedBy) {
  const direction = ascending ? 1 : -1;
  return (a: FileRow, b: FileRow) => {
    const diff = sort === 'relevance' ? (b.similarity ?? 0) - (a.similarity ?? 0) : sort === 'size' ? a.size - b.size : sort === 'modified' ? a.modified - b.modified : 0;
    return (diff || names.compare(a.name, b.name) || names.compare(a.path, b.path)) * direction;
  };
}

// Both inputs are sorted. The older row wins equal comparisons, just as if
// we had performed one stable sort over all rows in discovery order.
function merge(previous: FileRow[], added: FileRow[], compare: ReturnType<typeof comparator>) {
  if (!previous.length) return added;
  if (!added.length) return previous;
  if (compare(previous[previous.length - 1], added[0]) <= 0) return previous.concat(added);
  if (compare(added[added.length - 1], previous[0]) < 0) return added.concat(previous);

  const merged = new Array<FileRow>(previous.length + added.length);
  let i = 0, out = 0;
  for (const row of added) {
    // For a small incoming batch, skip long runs of older rows with a
    // binary search instead of doing thousands of locale comparisons.
    if (previous.length > added.length * 8) {
      let low = i, high = previous.length;
      while (low < high) {
        const mid = (low + high) >>> 1;
        if (compare(previous[mid], row) <= 0) low = mid + 1;
        else high = mid;
      }
      while (i < low) merged[out++] = previous[i++];
    } else {
      while (i < previous.length && compare(previous[i], row) <= 0) merged[out++] = previous[i++];
    }
    merged[out++] = row;
  }
  while (i < previous.length) merged[out++] = previous[i++];
  return merged;
}

function filterRows(rows: FileRow[], filter: string) {
  if (!filter) return rows;
  const term = filter.toLocaleLowerCase();
  return rows.filter(row => row.path.toLocaleLowerCase().includes(term) ||
    // An ordinary ASCII basename is already covered by the path check.
    // Match separately for Unicode context-sensitive casing and custom names.
    (!row.path.endsWith(row.name) || /[^\x00-\x7f]/.test(row.name)) && row.name.toLocaleLowerCase().includes(term));
}

export function exportRows(view: ResultView) {
  const rows = filterRows(view.groups.flat(), view.filter);
  // CSV contains file metadata only. Keep document text out of the export IPC.
  if (!rows.some(row => row.previews !== undefined || row.match_count !== undefined)) return rows;
  return rows.map(({ previews, match_count, ...metadata }) => metadata);
}

export function updateView(view: ResultView, action: Action): ResultView {
  switch (action.type) {
    case 'restore': return action.view;
    case 'clear':
      return action.relevance ? { ...emptyView, sort: 'relevance' } : view.sort === 'relevance' ? emptyView : { ...emptyView, sort: view.sort, ascending: view.ascending };
    case 'append': {
      if (!action.rows.length) return view;
      const compare = comparator(view);
      const added = action.rows.slice().sort(compare);
      const sorted = merge(view.sorted, added, compare);
      const visible = view.filter ? merge(view.visible, filterRows(added, view.filter), compare) : sorted;
      // Avoid a second full copy of all previous rows on every publication.
      return { ...view, groups: [...view.groups, action.rows], sorted, visible };
    }
    case 'sort': {
      const sort = action.field;
      const ascending = sort === view.sort ? !view.ascending : true;
      const sorted = view.groups.flat().sort(comparator({ sort, ascending }));
      return { ...view, sort, ascending, sorted, visible: filterRows(sorted, view.filter) };
    }
    case 'filter': {
      // Extending the folded substring can only narrow the previous matches.
      // No need to retain lowercase copies of all filenames and paths.
      const term = action.text.toLocaleLowerCase();
      const previous = view.filter.toLocaleLowerCase();
      const visible = term === previous ? view.visible :
        filterRows(term.includes(previous) ? view.visible : view.sorted, action.text);
      return { ...view, filter: action.text, visible };
    }
    case 'remove': {
      const keep = (row: FileRow) => row.path !== action.path;
      const sorted = view.sorted.filter(keep);
      const groups = view.groups.map(group => group.some(r => !keep(r)) ? group.filter(keep) : group);
      return { ...view, groups, sorted, visible: view.filter ? view.visible.filter(keep) : sorted };
    }
  }
}
