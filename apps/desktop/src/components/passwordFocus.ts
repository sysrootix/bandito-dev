// The native biometric sheet takes focus and can return it after IPC resolves.
export function createPasswordFocusGuard() {
  let active = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let generation = 0;

  function reset() {
    generation++;
    active = false;
    clearTimeout(timer);
  }

  return {
    get active() {
      return active;
    },
    begin() {
      reset();
      active = true;
      const request = generation;
      return (afterGrace: () => void) => {
        if (request !== generation) return;
        timer = setTimeout(() => {
          active = false;
          afterGrace();
        }, 600);
      };
    },
    reset,
  };
}
