/** Sends one job at a time. While one runs, only the newest of the others waits, because older settings no longer matter. */
export function newestOnly<T extends { id: number }>(send: (job: T) => void) {
  let running: number | undefined, next: T | undefined;
  const start = (job: T) => { running = job.id; send(job); };
  return {
    ask(job: T) { if (running === undefined) start(job); else next = job; },
    /** Call when any job is finished; the ones not sent from here are ignored. */
    done(id: number) {
      if (id !== running) return;
      const job = next;
      running = next = undefined;
      if (job) start(job);
    },
    /** Forgets the waiting job. */
    skip() { next = undefined; },
  };
}
