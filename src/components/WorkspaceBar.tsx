import React from 'react';
import { Bookmark, BookmarkPlus, ChevronDown, SquarePen, Settings, Trash2 } from 'lucide-react';
import appIcon from '../../src-tauri/icons/128x128.png';
import { SidebarGroup, type FolderControls } from './FolderLocations';
import { FolderChips, LocationPicker } from './LocationPicker';
import { CustomFilters } from './CustomFilters';
import { usePopup } from './usePopup';
import type { CustomFilter } from '../filterRules';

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

type Props = {
  sidebar: boolean;
  controls: FolderControls;
  library: Library;
  busy: boolean;
  onNew: () => void;
  onSave: () => void;
  onAppearance: () => void;
};

export function WorkspaceBar({ sidebar, controls, library, busy, onNew, onSave, onAppearance }: Props) {
  const { wrapper, open, close, toggle, panel } = usePopup();
  const mac = /Mac/.test(navigator.platform);
  return <>
    <div className="workspace-bar">
      {!sidebar && <Brand />}
      <span className="scope-label">Search in</span>
      <LocationPicker controls={controls} />
      <span className="spacer" />
      {!sidebar && <button className="workspace-new" aria-label="New search" title="Start over in the same folders"
        disabled={busy} onClick={onNew}><SquarePen /><span className="toolbar-label">New search</span></button>}
      <div className="saved-picker" ref={wrapper}>
        <button className="saved-toggle" aria-label="Saved searches" title="Saved searches and custom filters"
          {...toggle}><Bookmark /><span className="toolbar-label">Saved searches</span><ChevronDown /></button>
        {open && <div className="saved-menu" role="group" aria-label="Search library" {...panel}>
          <button className="save-search" aria-haspopup="dialog" onClick={() => { close(); onSave(); }} disabled={!controls.roots.length}>
            <BookmarkPlus />Save search
          </button>
          {!library.saved.length && <p>Save a search to reuse its folders and rules.</p>}
          <SavedItems library={library} close={close} />
        </div>}
      </div>
      <button className="icon-only appearance-settings" onClick={onAppearance} aria-label="Appearance settings"
        aria-haspopup="dialog" aria-keyshortcuts={mac ? 'Meta+,' : 'Control+,'}
        title={mac ? 'Appearance settings (Cmd+,)' : 'Appearance settings (Ctrl+,)'}><Settings /></button>
    </div>
    {!sidebar && <FolderChips controls={controls} />}
  </>;
}
