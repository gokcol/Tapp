import React, { useEffect, useId, useLayoutEffect, useRef, useState } from 'react';

// Both toolbar popovers return focus to their trigger on Escape. A pointer
// or Tab moving outside closes the panel without stealing the new focus.
export function usePopup() {
  const [open, setOpen] = useState(false);
  const wrapper = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const last = useRef(false);
  const id = useId();
  function buttons() {
    return Array.from(panel.current?.querySelectorAll<HTMLButtonElement>('button:not(:disabled)') ?? []);
  }
  function close() {
    setOpen(false);
    trigger.current?.focus();
  }
  useEffect(() => {
    if (!open) return;
    function dismiss(event: Event) {
      if (!wrapper.current?.contains(event.target as Node)) setOpen(false);
    }
    document.addEventListener('pointerdown', dismiss);
    document.addEventListener('focusin', dismiss);
    return () => {
      document.removeEventListener('pointerdown', dismiss);
      document.removeEventListener('focusin', dismiss);
    };
  }, [open]);
  useLayoutEffect(() => {
    if (open) buttons().at(last.current ? -1 : 0)?.focus();
  }, [open]);
  function navigate(event: React.KeyboardEvent) {
    if (event.key === 'Escape') {
      event.preventDefault();
      close();
      return;
    }
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    const items = buttons();
    const index = items.indexOf(document.activeElement as HTMLButtonElement);
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? -1 :
      event.key === 'ArrowDown' ? (index + 1) % items.length : index - 1;
    items.at(next)?.focus();
  }
  return {
    open, close, wrapper,
    toggle: {
      ref: trigger, 'aria-expanded': open, 'aria-controls': open ? id : undefined,
      onClick: () => {
        last.current = false;
        if (open) close();
        else setOpen(true);
      },
      onKeyDown: (event: React.KeyboardEvent) => {
        if (open) navigate(event);
        else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
          event.preventDefault();
          last.current = event.key === 'ArrowUp';
          setOpen(true);
        }
      },
    },
    panel: { id, ref: panel, onKeyDown: navigate },
  };
}
