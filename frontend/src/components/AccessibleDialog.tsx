import { useLayoutEffect, useRef, type ReactNode, type RefObject } from 'react';
import { createPortal } from 'react-dom';

const FOCUSABLE_SELECTOR = [
  'a[href]',
  'area[href]',
  'button:not([disabled])',
  'input:not([disabled]):not([type="hidden"])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  'iframe',
  'object',
  'embed',
  '[contenteditable]',
  '[tabindex]:not([tabindex="-1"])',
].join(',');

const dialogStack: HTMLDivElement[] = [];

interface AccessibleDialogProps {
  children: ReactNode;
  labelledBy: string;
  closeOnBackdrop?: boolean;
  closeOnEscape?: boolean;
  initialFocusRef?: RefObject<HTMLElement | null>;
  onClose: () => void;
}

function getFocusableElements(dialog: HTMLElement) {
  return Array.from(dialog.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)).filter(
    (element) => !element.hidden && element.getAttribute('aria-hidden') !== 'true',
  );
}

export default function AccessibleDialog({
  children,
  labelledBy,
  closeOnBackdrop = true,
  closeOnEscape = true,
  initialFocusRef,
  onClose,
}: AccessibleDialogProps) {
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const overlayRef = useRef<HTMLDivElement | null>(null);
  const onCloseRef = useRef(onClose);
  const closeOnBackdropRef = useRef(closeOnBackdrop);
  const closeOnEscapeRef = useRef(closeOnEscape);
  const initialFocusRefRef = useRef(initialFocusRef);
  const previouslyFocusedRef = useRef<HTMLElement | null>(
    document.activeElement instanceof HTMLElement ? document.activeElement : null,
  );

  onCloseRef.current = onClose;
  closeOnBackdropRef.current = closeOnBackdrop;
  closeOnEscapeRef.current = closeOnEscape;
  initialFocusRefRef.current = initialFocusRef;

  useLayoutEffect(() => {
    const dialog = dialogRef.current;
    const overlay = overlayRef.current;
    if (!dialog || !overlay) {
      return undefined;
    }

    const activeDialog = dialog;
    dialogStack.push(overlay);

    const previouslyFocused = previouslyFocusedRef.current;
    const appRoot = document.getElementById('root');
    const backgroundElements = [
      ...(appRoot
        ? [appRoot]
        : Array.from(document.body.children).filter(
            (element): element is HTMLElement => element !== overlay,
          )),
      ...Array.from(document.querySelectorAll<HTMLElement>('.modal-overlay')).filter(
        (element) => element !== overlay,
      ),
    ].filter((element, index, elements) => elements.indexOf(element) === index);
    const previousBackgroundState = backgroundElements.map((element) => ({
      ariaHidden: element.getAttribute('aria-hidden'),
      inert: element.inert,
      element,
    }));

    for (const element of backgroundElements) {
      element.inert = true;
      element.setAttribute('aria-hidden', 'true');
    }

    const focusInitialElement = () => {
      const requestedElement = initialFocusRefRef.current?.current;
      const focusableElements = getFocusableElements(activeDialog);
      const target =
        requestedElement && focusableElements.includes(requestedElement)
          ? requestedElement
          : focusableElements[0] ?? activeDialog;
      target.focus({ preventScroll: true });
    };

    focusInitialElement();

    function handleKeyDown(event: KeyboardEvent) {
      if (dialogStack[dialogStack.length - 1] !== overlay) {
        return;
      }

      if (event.key === 'Escape') {
        if (closeOnEscapeRef.current) {
          event.preventDefault();
          onCloseRef.current();
        }
        return;
      }

      if (event.key !== 'Tab') {
        return;
      }

      const focusableElements = getFocusableElements(activeDialog);
      if (focusableElements.length === 0) {
        event.preventDefault();
        activeDialog.focus({ preventScroll: true });
        return;
      }

      const activeElement = document.activeElement;
      const firstElement = focusableElements[0];
      const lastElement = focusableElements[focusableElements.length - 1];
      if (
        event.shiftKey &&
        (!activeDialog.contains(activeElement) || activeElement === firstElement)
      ) {
        event.preventDefault();
        lastElement.focus({ preventScroll: true });
      } else if (
        !event.shiftKey &&
        (!activeDialog.contains(activeElement) || activeElement === lastElement)
      ) {
        event.preventDefault();
        firstElement.focus({ preventScroll: true });
      }
    }

    function handleFocusIn(event: FocusEvent) {
      if (dialogStack[dialogStack.length - 1] !== overlay) {
        return;
      }

      if (activeDialog.contains(event.target as Node)) {
        return;
      }

      focusInitialElement();
    }

    document.addEventListener('keydown', handleKeyDown, true);
    document.addEventListener('focusin', handleFocusIn);

    return () => {
      document.removeEventListener('keydown', handleKeyDown, true);
      document.removeEventListener('focusin', handleFocusIn);

      const stackIndex = dialogStack.indexOf(overlay);
      if (stackIndex >= 0) {
        dialogStack.splice(stackIndex, 1);
      }

      for (const { ariaHidden, element, inert } of previousBackgroundState) {
        element.inert = inert;
        if (ariaHidden === null) {
          element.removeAttribute('aria-hidden');
        } else {
          element.setAttribute('aria-hidden', ariaHidden);
        }
      }

      if (previouslyFocused?.isConnected && previouslyFocused !== document.body) {
        previouslyFocused.focus({ preventScroll: true });
      }

      if (
        previouslyFocused !== document.body &&
        document.activeElement === previouslyFocused
      ) {
        return;
      }

      const previousOverlay = dialogStack[dialogStack.length - 1];
      const previousDialog = previousOverlay?.querySelector<HTMLElement>(
        '[role="dialog"]',
      );
      if (previousDialog) {
        const fallbackTarget = getFocusableElements(previousDialog)[0] ?? previousDialog;
        fallbackTarget.focus({ preventScroll: true });
      }
    };
  }, []);

  function handleBackdropClick(event: React.MouseEvent<HTMLDivElement>) {
    if (
      closeOnBackdropRef.current &&
      event.target === event.currentTarget
    ) {
      onCloseRef.current();
    }
  }

  return createPortal(
    <div
      ref={overlayRef}
      className="modal-overlay"
      role="presentation"
      onClick={handleBackdropClick}
    >
      <div
        ref={dialogRef}
        aria-labelledby={labelledBy}
        aria-modal="true"
        role="dialog"
        tabIndex={-1}
      >
        {children}
      </div>
    </div>,
    document.body,
  );
}
