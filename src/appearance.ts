export const APPEARANCE_KEY = 'myfind-appearance';

export const choices = {
  theme: { system: 'System', light: 'Light', dark: 'Dark' },
  accent: { indigo: 'Indigo', ocean: 'Ocean', teal: 'Teal', calico: 'Calico', plum: 'Plum' },
  buttons: { solid: 'Solid', soft: 'Soft', outline: 'Outline' },
  toolbar: { labels: 'Icons + text', icons: 'Icons only' },
  text: { default: 'Default', large: 'Large', extra: 'Extra large' },
  density: { comfortable: 'Comfortable', compact: 'Compact' },
  corners: { square: 'Square', rounded: 'Rounded', pill: 'Pill' },
  dividers: { show: 'Show', hide: 'Hide' },
} as const;

export type Appearance = { [K in keyof typeof choices]: keyof typeof choices[K] };

// Keep the user's system/light/dark choice independent of the layout and palette.
export const looks = {
  Classic: { accent: 'indigo', buttons: 'solid', toolbar: 'labels', text: 'default',
    density: 'comfortable', corners: 'rounded', dividers: 'show' },
  Minimal: { accent: 'teal', buttons: 'outline', toolbar: 'icons', text: 'default',
    density: 'compact', corners: 'square', dividers: 'hide' },
  Comfortable: { accent: 'calico', buttons: 'soft', toolbar: 'labels', text: 'large',
    density: 'comfortable', corners: 'pill', dividers: 'show' },
} as const satisfies Record<string, Omit<Appearance, 'theme'>>;

export const defaults: Appearance = { theme: 'system', ...looks.Classic };

export function selectedLook(appearance: Appearance) {
  return Object.keys(looks).find(key => {
    const values = looks[key as keyof typeof looks];
    return Object.entries(values).every(([k, v]) => appearance[k as keyof Appearance] === v);
  }) ?? 'Custom';
}

export function readAppearance(): Appearance {
  const result = { ...defaults };
  try {
    if (localStorage.getItem('myfind-compact') === 'true') result.density = 'compact';
    const stored = JSON.parse(localStorage.getItem(APPEARANCE_KEY) || 'null');
    for (const key of Object.keys(choices) as (keyof Appearance)[]) {
      const value: unknown = stored?.[key];
      if (typeof value === 'string' && Object.hasOwn(choices[key], value)) {
        Object.assign(result, { [key]: value });
      }
    }
  } catch { /* Malformed or unavailable storage should never prevent launch. */ }
  return result;
}

export function displayAppearance(appearance: Appearance) {
  const root = document.documentElement;
  Object.assign(root.dataset, appearance);
  const system = appearance.theme === 'system' ? window.matchMedia?.('(prefers-color-scheme: dark)') : undefined;
  const update = () => {
    root.dataset.scheme = appearance.theme === 'dark' || system?.matches ? 'dark' : 'light';
  };
  update();
  system?.addEventListener('change', update);
  return () => system?.removeEventListener('change', update);
}
