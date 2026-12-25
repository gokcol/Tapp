// The budget is measured in binary units. Report the same units for on-disk
// allocation, including pages SQLite can reuse within the database.
const MiB = 1024 * 1024;

function amount(bytes: number) {
  if (bytes === 0) return '0 MiB';
  if (bytes < MiB) return Math.ceil(bytes / 1024) + ' KiB';
  if (bytes < 1024 * MiB) return Number((bytes / MiB).toFixed(1)) + ' MiB';
  return Number((bytes / (1024 * MiB)).toFixed(2)) + ' GiB';
}

export function budgetLabel(mib: number) {
  return amount(mib * MiB);
}

export function indexStorage(bytes: number, mib: number) {
  const limit = mib * MiB;
  const ratio = bytes / limit;
  const percent = Math.floor(ratio * 100);
  const used = amount(bytes);
  const budget = budgetLabel(mib);
  const remaining = bytes > limit ? amount(bytes - limit) + ' over budget' :
    bytes === limit ? 'Budget reached' : amount(limit - bytes) + ' remaining';
  return { used, budget, ratio, percent, remaining };
}
