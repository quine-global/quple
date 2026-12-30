// Whether the next call starts with the mic and camera off: as they were at
// the end of the last call, and on for the first one.

/**
 * What to remember, given what was remembered (`last`), what the meeting
 * says now (`now`), and whether each has worked in this call (`worked`).
 * Jitsi also says "muted" for a mic or camera it couldn't open (macOS still
 * asking, or access denied). That isn't you switching it off, so going from
 * on to off only counts for one that has worked.
 */
export function nextMedia(last, now, worked) {
  return {
    audioMuted: now.audioMuted && (worked.audio || last.audioMuted),
    videoMuted: now.videoMuted && (worked.video || last.videoMuted),
  };
}
