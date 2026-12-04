import { useCallback, useEffect, useRef, useState } from "react";

export interface ArmedAction {
  /** True while the button is waiting for the confirming second click. */
  armed: boolean;
  /** Call on click: first call arms, second call within the window runs `onConfirm`. */
  trigger: () => void;
  /** Cancel the pending confirmation. */
  disarm: () => void;
}

/**
 * Two-step confirmation for destructive actions: the first click arms the control,
 * the second click within `timeoutMs` runs the action. Anything that unmounts or
 * times out disarms automatically.
 */
export function useArmedAction(onConfirm: () => void, timeoutMs = 3000): ArmedAction {
  const [armed, setArmed] = useState(false);
  const timerRef = useRef<number | null>(null);
  const onConfirmRef = useRef(onConfirm);

  useEffect(() => {
    onConfirmRef.current = onConfirm;
  }, [onConfirm]);

  const disarm = useCallback(() => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    setArmed(false);
  }, []);

  useEffect(() => disarm, [disarm]);

  const trigger = useCallback(() => {
    if (!armed) {
      setArmed(true);
      timerRef.current = window.setTimeout(() => {
        timerRef.current = null;
        setArmed(false);
      }, timeoutMs);
      return;
    }
    disarm();
    onConfirmRef.current();
  }, [armed, disarm, timeoutMs]);

  return { armed, trigger, disarm };
}
