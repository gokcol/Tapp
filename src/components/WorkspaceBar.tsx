import React from 'react';
import { ArrowUpCircle, BookOpen, CircleHelp, Info, RefreshCw, Sparkles, X, Bookmark, BookmarkPlus, ChevronDown, ChevronLeft, ChevronRight, History, SquarePen, Settings, Trash2 } from 'lucide-react';
import appIcon from '../../src-tauri/icons/128x128.png';
import { SidebarGroup, type FolderControls } from './FolderLocations';
import { FolderChips, LocationPicker } from './LocationPicker';
import { CustomFilters } from './CustomFilters';
import { usePopup } from './usePopup';
import type { UpdatePage, useAppUpdates } from './useAppUpdates';
import { isBound, searchScopes, type CustomFilter, type FilterRule } from '../filterRules';
import { folderName } from '../locations.mjs';
import { summary } from './RuleEditor';
import type { HistoryControls } from './searchHistory';
import type { SearchRecipe } from './useSearchDraft';

export function Brand() {
  return <div className="brand">
    <img src={appIcon} alt="Searching calico cat" />
    <div>
      <div className="brand-name">Tapp Find</div>
      <div className="brand-subtitle">File &amp; Content Search</div>
    </div>
  </div>;
}

type Library = {
  saved: { name: string; roots: string[] }[];
  filters: CustomFilter[];
  onRestore: (index: number) => void;
  onRemove: (index: number) => void;
  onApply: (item: CustomFilter) => void;
  onDelete: (item: CustomFilter) => void;
};

export function SavedItems({ library, close }: { library: Library; close?: () => void }) {
  const { saved, filters, onRestore, onRemove, onApply, onDelete } = library;
  return <>
    {!!saved.length && <SidebarGroup name="Saved searches">
      {saved.map((search, index) => <div className="location shortcut" key={index}>
        <button title={search.roots.join('\n')} onClick={() => { close?.(); onRestore(index); }}>
          <Bookmark /><span>{search.name}</span>
        </button>
        <button className="icon-only hover-action" aria-label={'Remove saved search ' + search.name}
          title="Remove saved search" aria-haspopup="dialog" onClick={() => { close?.(); onRemove(index); }}><Trash2 /></button>
      </div>)}
    </SidebarGroup>}
    <CustomFilters filters={filters} onApply={item => { close?.(); onApply(item); }}
      onRemove={item => { close?.(); onDelete(item); }} />
  </>;
}

function describeRule(rule: FilterRule) {
  if (rule === 'week') return 'Recently modified';
  if (isBound(rule)) return (rule.field === 'created' ? 'Created' : 'Modified') + ' last ' + rule.period;
  return summary(rule);
}

function searchTitle({ text, manual }: SearchRecipe) {
  const term = text.trim();
  const name = term || (manual.length ? describeRule(manual[0]) : 'All items');
  const extra = manual.length - (term ? 0 : 1);
  return extra > 0 ? name + ' (+' + extra + ')' : name;
}

function HistoryArrows({ back, forward, disabled, rerun }: HistoryControls) {
  const previous = React.useMemo(() => back && searchTitle(back.recipe), [back?.recipe]);
  const next = React.useMemo(() => forward && searchTitle(forward.recipe), [forward?.recipe]);
  return <div className="history-arrows" role="group" aria-label="Search history">
    <button className="icon-only" aria-label="Previous search" title={previous ? 'Rerun previous search · ' + previous : 'Previous search'}
      disabled={disabled || !back} onClick={() => back && rerun(back)}><ChevronLeft /></button>
    <button className="icon-only" aria-label="Next search" title={next ? 'Rerun next search · ' + next : 'Next search'}
      disabled={disabled || !forward} onClick={() => forward && rerun(forward)}><ChevronRight /></button>
  </div>;
}

function RecentSearches({ navigation, close }: { navigation: HistoryControls; close: () => void }) {
  const { recent, clear, rerun, disabled } = navigation;
  return <SidebarGroup name="Recent searches" action={<button aria-label="Clear recent searches" disabled={disabled}
    onClick={() => { close(); clear(); }}>Clear</button>}>
    <p>Choose a search to run it again. History clears when you quit.</p>
    {recent.map((recipe, i) => {
      const { roots, options, text, manual } = recipe;
      const name = searchTitle(recipe);
      const scope = searchScopes[options.scope];
      const location = roots.length > 1 ? roots.length + ' folders' : folderName(roots[0]);
      return <div className="location shortcut history-item" key={i}>
        <button title={[scope, text.trim(), ...manual.map(describeRule), ...roots].filter(Boolean).join('\n')} disabled={disabled}
          onClick={() => { close(); rerun({ recipe }); }}>
          <History /><span><bdi>{name}</bdi><small>{scope} · <bdi>{location}</bdi></small></span>
        </button>
      </div>;
    })}
  </SidebarGroup>;
}

type Props = {
  updates: ReturnType<typeof useAppUpdates>;
  sidebar: boolean;
  controls: FolderControls;
  library: Library;
  navigation: HistoryControls;
  busy: boolean;
  onNew: () => void;
  onSave: () => void;
  onAppearance: () => void;
};

export function WorkspaceBar({ updates, sidebar, controls, library, navigation, busy, onNew, onSave, onAppearance }: Props) {
  const { wrapper, open, close, toggle, panel } = usePopup();
  const mac = /Mac/.test(navigator.platform);
  return <>
    <div className="workspace-bar">
      {!sidebar && <Brand />}
      {!!navigation.recent.length && <HistoryArrows {...navigation} />}
      <span className="scope-label">Search in</span>
      <LocationPicker controls={controls} />
      <span className="spacer" />
      {!sidebar && <button className="workspace-new" aria-label="New search" title="Start over in the same folders"
        disabled={busy} onClick={onNew}><SquarePen /><span className="toolbar-label">New search</span></button>}
      <div className="saved-picker" ref={wrapper}>
        <button className="saved-toggle" aria-label="Saved searches" title="Saved searches, custom filters and recent searches"
          {...toggle}><Bookmark /><span className="toolbar-label">Saved searches</span><ChevronDown /></button>
        {open && <div className="saved-menu" role="group" aria-label="Search library" {...panel}>
          <button className="save-search" aria-haspopup="dialog" onClick={() => { close(); onSave(); }} disabled={!controls.roots.length}>
            <BookmarkPlus />Save search
          </button>
          {!library.saved.length && <p>Save a search to reuse its folders and rules.</p>}
          <SavedItems library={library} close={close} />
          {!!navigation.recent.length && <RecentSearches navigation={navigation} close={close} />}
        </div>}
      </div>
      <InformationMenu updates={updates} />
      <button className="icon-only appearance-settings" onClick={onAppearance} aria-label="Appearance settings"
        aria-haspopup="dialog" aria-keyshortcuts={mac ? 'Meta+,' : 'Control+,'}
        title={mac ? 'Appearance settings (Cmd+,)' : 'Appearance settings (Ctrl+,)'}><Settings /></button>
    </div>
    {!sidebar && <FolderChips controls={controls} />}
  </>;
}

function InformationMenu({ updates }: Pick<Props, 'updates'>) {
  const { wrapper, open, close, toggle, panel } = usePopup();
  const { available, unread, updateTitle } = updates;
  function choose(page: UpdatePage) {
    close();
    updates.open(page);
  }
  return <div className="info-picker" ref={wrapper}>
    <button className="icon-only app-updates" aria-label="Help and app information"
      aria-description={available ? 'Update available' : unread ? 'New release notes' : undefined}
      title={available ? 'Update available' : 'Help and app information'} aria-haspopup="menu" {...toggle}>
      {available ? <ArrowUpCircle /> : <CircleHelp />}
      {available && <span className="update-dot" aria-hidden="true" />}
    </button>
    {open && <div className="info-menu" role="menu" aria-label="Help and app information" {...panel}>
      <button role="menuitem" onClick={() => choose('help')}><BookOpen />Help &amp; tutorials<kbd aria-hidden="true">F1</kbd></button>
      <button role="menuitem" onClick={() => choose('whats-new')}><Sparkles />What’s New
        {unread && <span className="update-dot" aria-hidden="true" />}
      </button>
      {updateTitle && <button role="menuitem" onClick={() => choose('updates')}><RefreshCw />{updateTitle}</button>}
      {available && <button role="menuitem" className="notice-dismiss" onClick={() => { close(); updates.dismiss(); }}>
        <X />Dismiss update notice
      </button>}
      <hr />
      <button role="menuitem" onClick={() => choose('about')}><Info />About Tapp Find</button>
    </div>}
  </div>;
}
