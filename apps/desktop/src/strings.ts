// Every piece of text the interface shows, in one place, so that other languages can be added
// without touching components. English is the only language for now.

export const strings = {
  views: {
    label: "Views",
    downloads: "Downloads",
  },
  toolbar: {
    settings: "Settings",
    add: "Add",
    addMany: "Add many",
    // The media manager's dialog (Phase 8, subphase 8D).
    addMedia: "Add media",
  },
  groups: {
    all: "All",
    at_work: "At work",
    waiting: "Waiting",
    paused: "Paused",
    waits_for_you: "Waits for you",
    failed: "Failed",
    completed: "Completed",
    // The groups of the queues (Phase 6, subphase 6F), and the filter by category beside them.
    queues: "Queues",
    idle: "idle",
    idleQueue: "This queue is idle: its downloads wait until it is started.",
    hideQueues: "Hide the queues",
    showQueues: "Show the queues",
    queuesNotRead: (reason: string) => `The queues could not be read. ${reason}`,
    category: "Category",
    everyCategory: "Every category",
  },
  list: {
    // What the table is called, by the group it shows.
    labels: {
      all: "All downloads",
      at_work: "Downloads at work",
      waiting: "Waiting downloads",
      paused: "Paused downloads",
      waits_for_you: "Downloads that wait for you",
      failed: "Failed downloads",
      completed: "Completed downloads",
    },
    ofQueue: (name: string) => `Downloads of the queue ${name}`,
    // While a queue is shown the list is in the queue's order, and the heads sort nothing.
    inQueueOrder: "In the order of the queue",
    columns: {
      name: "Name",
      size: "Size",
      progress: "Progress",
      speed: "Speed",
      time_left: "Time left",
      state: "State",
      added: "Added",
      completed: "Completed",
      connections: "Connections",
      address: "Address",
      queue: "Queue",
      // The columns of the Videos and Music views (Phase 8, subphase 8D), from what is on
      // record of the media a download is; shown in those views and nowhere else.
      title: "Title",
      creator: "Creator",
      duration: "Duration",
      resolution: "Resolution",
    },
    // What the cell of the queue says of a download whose queue holds it back.
    heldByQueue: (queue: string) => `${queue} (idle)`,
    // What the cell of the state says of a transfer yt-dlp makes while it is at work (Phase 8,
    // subphase 8E).
    handledByTool: (state: string) => `${state} (handled by yt-dlp)`,
    // What the cell of the state says of the download's job while one is queued or running,
    // or where the latest failed (Phase 9, subphase 9C; docs/phase-9-plan.md, section 4.7).
    jobs: {
      queued: {
        merge: "Merge waiting",
        remux: "Remux waiting",
        convert: "Conversion waiting",
        split: "Split waiting",
      },
      running: { merge: "Merging", remux: "Remuxing", convert: "Converting", split: "Splitting" },
      withPercent: (what: string, percent: string) => `${what} ${percent}`,
      failed: "Job failed",
    },
    states: {
      queued: "Waiting",
      connecting: "Connecting",
      downloading: "Fetching",
      waiting_retry: "Waiting to try again",
      needs_attention: "Waits for you",
      paused: "Paused",
      stopped: "Stopped",
      verifying: "Checking",
      processing: "Processing",
      completed: "Completed",
      failed: "Failed",
    },
    search: "Search",
    searchLabel: "Search the downloads",
    found: (count: string) => `${count} found`,
    reading: "Reading the downloads.",
    rowOnItsWay: "Reading this row.",
    notRead: (reason: string) => `The downloads could not be read. ${reason}`,
    outOfDate: (reason: string) =>
      `This list could not be read again and may be out of date. ${reason}`,
    tryAgain: "Try again",
    emptyHeading: "No downloads yet",
    emptyBody:
      "Nothing is on record. To add a download, press Add and give the address of a file; or paste an address into this window, or drop one on it. Nothing is added before you say so.",
    emptyGroup: "No download is in this group.",
    noneFound: (text: string) => `No download here has “${text}” in its name or its address.`,
    tooLong: (shown: string) =>
      `This list is too long to be laid out to its end: its first ${shown} rows can be scrolled to. A group or a search makes it shorter.`,
  },
  quit: {
    title: "Quit while downloads are active?",
    count: (active: number) =>
      active === 1 ? "One download is active." : `${String(active)} downloads are active.`,
    uncertain: "The engine could not confirm how many downloads are active.",
    note: "Quitting saves progress for the next launch. Servers without resume support may require starting again.",
    stay: "Stay in tray",
    cancel: "Go back",
    quit: "Quit and resume next time",
    // Phase 7 (docs/roadmap.md, D117): offered while the engine keeps downloading after a quit.
    keep: "Quit and keep downloading",
  },
  opening: {
    file: "Open file",
    folder: "Open folder",
    unsupported: "Opening files and folders is not built for this system.",
    unfinished: "Complete the download first.",
  },
  detail: {
    title: "Download details",
    selectOne: "Choose one download to see its details.",
    removed: "This download was removed.",
    unavailable: "Could not read this download.",
    accepted: "The engine accepted the change.",
    busy: "Working…",
    retry: "Read again",
    currentHash: (digest: string) => `Current file: ${digest}`,
    summary: "File and source",
    disk: "Saved parts",
    unknown: "Unknown",
    yes: "Yes",
    no: "No",
    saved: (done: string, total: string) => `${done} of ${total} on disk`,
    part: (start: string, end: string) => `Bytes ${start}–${end}`,
    ranges: "Byte ranges",
    identity: "Source identity",
    identities: { none: "None", weak: "Weak", strong: "Strong" },
    // What is on record of the media a download is (Phase 8, subphase 8D).
    media: {
      heading: "Media",
      title: "Title",
      creator: "Creator",
      duration: "Duration",
      resolution: "Resolution",
      kind: "Kind",
      kinds: { video: "Video", audio: "Audio" },
      picture: "The picture of the item",
      // Who makes the transfer (subphase 8E).
      transfer: "Transfer",
      byTheEngine: "By the engine's own connections",
      byTheTool: "Handled by yt-dlp",
      // The download's job, where it has one (Phase 9, subphase 9C).
      job: "Job",
      jobOf: (kind: string, state: string, number: string) => `${kind}, ${state} (job ${number})`,
      jobKinds: {
        merge: "Merge",
        remux: "Remux",
        convert: "Conversion",
        split: "Split",
        thumbnail: "Thumbnail",
      },
      jobStates: {
        queued: "waiting",
        running: "running",
        completed: "completed",
        failed: "failed",
        cancelled: "cancelled",
      },
    },
    // What the copy of FFmpeg in use can do with the file (Phase 9, subphase 9C;
    // docs/phase-9-plan.md, section 4.6): asked of the engine on the click, each operation
    // with the name its output would be given, which can be changed.
    convert: {
      heading: "Convert",
      open: "Convert…",
      asking: "Asking what the file allows…",
      nothing: "The copy of FFmpeg in use can do nothing with this file.",
      refused: (reason: string) => `Nothing can be offered. ${reason}`,
      remux: (container: string) =>
        `Put into ${container} (stream copy of the picture and the sound; subtitles, attachments and data streams are left out)`,
      extract: (extension: string) => `Take the sound out, into ${extension} (stream copy)`,
      audio: (codec: string) => `Convert the sound to ${codec}`,
      video: (encoder: string, hardware: boolean) =>
        hardware
          ? `Convert the picture to H.264 (${encoder}, by the hardware)`
          : `Convert the picture to H.264 (${encoder})`,
      split: (count: string, folder: string) =>
        `Split by chapter: ${count} files into the folder ${folder}`,
      outputName: "Name of the output",
      folderName: "Name of the folder",
      kbps: "Bit rate of the sound (kbit/s, 32 to 512)",
      quality: "Quality of the picture (0 to 51, lower is better; 23 is usual)",
      queue: "Queue the job",
      queued: (number: string) => `Queued as job ${number}. The row says how it goes.`,
      jobActive: (reason: string) => `${reason}`,
      cancelThat: "Cancel that job",
      cancelled: "The job was cancelled.",
      note: "The file is never changed: the output is written beside it, under the next free name where this one is taken.",
    },
    // The chapters of a long mix (subphase 8F).
    chapters: {
      heading: (count: string) => `Chapters (${count})`,
      span: (start: string, end: string) => `${start} to ${end}`,
      untitled: (number: string) => `Chapter ${number}`,
      note: "As the source lists them. A completed download is split by them under Convert…",
    },
    partial: "Partial file",
    generation: "Restarts from zero",
    final: "Final address",
    type: "File type",
    retries: "Consecutive failures",
    next: "Next attempt",
    private: "Local network allowed",
    stored: "Sign-in stored",
    // Phase 7 (subphase 7D): where the download came from, where a browser handed it over;
    // Phase 8 (subphase 8B): whether it goes with the browser's session.
    origin: "Handed over by",
    withSession: (browser: string) => `${browser}, with its session`,
    executes: "Opening this file can run a program.",
    disguised: "The name disguises a program as another kind of file.",
    integrity: "Integrity",
    reference: "Expected",
    actual: "Calculated",
    compute: "Calculate SHA-256",
    origins: {
      user: "Provided by you",
      server: "Provided by the server",
      checksum_text: "From checksum text",
    },
    levels: {
      pending: "Not checked yet",
      hash_verified: "Digest matched",
      size_verified: "Size matched; no digest verified",
      unverified: "Not verified",
      mismatch: "Digest mismatch",
    },
    history: "Recent history",
    noHistory: "No history recorded.",
    kinds: {
      added: "Added",
      state: "State",
      taken_up: "Resumed",
      started_over: "Started over",
      answered: "Answered",
      new_address: "Address replaced",
      verified: "Integrity check",
      noted: "Engine note",
    },
    notes: {
      server_digest_invalid: "Ignored a malformed server digest.",
      server_digest_algorithm: "Unsupported server digest algorithm.",
      server_digest_of_a_part: "The server digest covered only part of the file.",
      server_digest_of_other_bytes: "The server digest covered different bytes.",
      not_marked_as_downloaded: "The file could not be marked as downloaded.",
      volume_cannot_sync: "This volume cannot confirm writes to disk.",
      proxy_search_not_followed: "Automatic proxy detection was not attempted.",
      handed_to_tool: "The source refused the file: the transfer was handed to yt-dlp.",
    },
    edit: "Change download options",
    save: "Save changes",
    address: "Address",
    replacement: "New address",
    replace: "Replace address",
    retained: "The engine checks the source before reusing saved parts.",
    clearName: "Use the server or address name",
    clearDigest: "Remove the expected digest",
    newDigest: "New expected digest",
    check: "Check again",
    proxyLogin:
      "The proxy needs a sign-in for all downloads. Do not enter it as a server password. Proxy settings are not available in this window yet.",
    waits: {
      file_exists: "A file with this name already exists. Overwriting replaces that file.",
      credentials: "Sign in to the source server for this download.",
      url_expired: "This address expired. Replace it or try the same address again.",
      disk_full:
        "Free space on the destination drive, or change the folder below if no data is saved.",
      proxy_setting: "Check the system proxy settings. This window cannot change the proxy yet.",
      private_target:
        "This address leads to the local network. Allow it only if you trust the destination.",
      source_changed: "The source changed. Starting over discards the saved parts.",
      cannot_continue:
        "The server cannot resume this file. Starting over discards the saved parts.",
      digest_mismatch:
        "The digest did not match. Downloading again discards the saved file. Keeping it may be unsafe.",
    },
    answers: {
      try_again: "Try again",
      credentials: "Sign in",
      rename: "Rename",
      overwrite: "Overwrite",
      skip: "Skip",
      start_over: "Start over",
      allow_private: "Allow for this download",
      keep_anyway: "Keep anyway",
    },
    confirm: (label: string) => `Confirm: ${label}`,
    again: "Download again",
    failed: "Check the source and destination, then use Start in the list to retry.",
    errors: {
      protocol_unsupported: "Incompatible engine protocol",
      bad_request: "Invalid request",
      unknown_method: "Unknown command",
      forbidden_for_role: "Command not permitted",
      handshake_required: "Reconnect to the engine",
      engine_unavailable: "Engine unavailable",
      unsupported: "Not supported",
      internal: "Engine error",
      url_invalid: "Invalid address",
      url_blocked: "Address blocked",
      path_invalid: "Invalid path",
      not_found: "Not found",
      conflict: "Conflicting change",
      // The refusals of the media manager (Phase 8, subphase 8D).
      not_acknowledged: "The Media page's words have not been acknowledged",
      tool_missing: "A tool is missing",
      tool_failed: "The tool failed",
      output_too_large: "The tool printed too much",
      proxy_needs_sign_in: "The proxy has a sign-in, which no tool is given",
      // The refusals of the jobs of the media manager (Phase 9, subphase 9A).
      job_active: "A job of this download is at work",
      job_input_missing: "The file of this download is not where the record says",
      operation_unavailable: "This cannot be done with the file or the tool at hand",
      no_chapters: "The download has no chapters",
      net_reset: "Connection lost",
      net_offline: "Network offline",
      net_dns: "Server name not found",
      net_timeout: "Connection timed out",
      tls_error: "Secure connection failed",
      auth_required: "Sign-in required",
      proxy_auth_required: "Proxy sign-in required",
      proxy_setting: "Proxy settings need attention",
      http_403: "Access denied",
      http_404: "File not found",
      http_429: "Too many requests",
      http_503: "Service unavailable",
      http_5xx: "Server failure",
      http_error: "HTTP request failed",
      url_expired: "Address expired",
      redirect_limit: "Too many redirects",
      redirect_invalid: "Invalid redirect",
      range_invalid: "Invalid byte range",
      source_changed: "Source changed",
      encoding_unsupported: "Unsupported encoding",
      size_limit: "Size limit exceeded",
      disk_full: "Disk full",
      fs_permission: "File access denied",
      fs_exists: "File already exists",
      fs_too_large: "File too large for this volume",
      part_missing: "Partial file missing",
      part_corrupt: "Partial file damaged",
      hash_mismatch: "Digest mismatch",
    },
  },
  commands: {
    toolbar: "Commands for downloads",
    labels: {
      details: "Details",
      start: "Start",
      pause: "Pause",
      resume: "Resume",
      stop: "Stop",
      remove: "Remove",
      copy: "Copy address",
      clear_completed: "Clear completed",
      // The commands of the queues (Phase 6, subphase 6F; docs/phase-6-plan.md, section 4.8).
      move_to_queue: "Move to queue…",
      move_up: "Move up",
      move_down: "Move down",
      move_to_top: "Move to the top",
      move_to_end: "Move to the end",
    },
    menu: "Commands for the selected downloads",
    more: "More",
    moreMenu: "More commands",
    queuesMenu: "The queue to move the selected downloads to",
    // Why a command of the queues is not offered.
    noQueues: "This engine serves no queues.",
    oneQueueOnly: "There is no other queue to move to.",
    notWithinAQueue: (label: string) =>
      `${label} is for the list of one queue: choose a queue beside the list first.`,
    onlyOneMoves: (label: string) => `${label} moves one download at a time.`,
    alreadyThere: (label: string) => `${label} does nothing: the download is there already.`,
    moveNotForEverything: "The downloads that are moved are selected one by one.",
    // What a move did, for whoever listens and does not look.
    moved: (name: string, where: string) => `${name} ${where}`,
    movedUp: "moved up",
    movedDown: "moved down",
    movedToTop: "moved to the top",
    movedToEnd: "moved to the end",
    movedToPlace: (place: number) => `moved to place ${String(place)}`,
    movedToQueue: (downloads: string, queue: string) => `Moved ${downloads} to the queue ${queue}.`,
    notMoved: (reason: string) => `The download could not be moved. ${reason}`,
    // Why a command is not offered. A button that is not offered says so to whoever asks it.
    busy: "The last command is still being carried out.",
    nothingSelected: "No download is selected, and the keys are on none.",
    doesNothingForOne: (label: string, how: string) =>
      `${label} does nothing for a download that ${how}.`,
    doesNothingForSeveral: (label: string, count: string) =>
      `${label} does nothing for any of the ${count} selected downloads.`,
    doesNothingHere: (label: string) =>
      `${label} does nothing for any download that is listed here.`,
    startInstead: "Start begins it again.",
    nothingListed: "No download is listed here.",
    nothingCompleted: "No download is complete.",
    copyNotForEverything:
      "The addresses of everything that is listed are not copied at once. Select the downloads one by one.",
    // How a download is, for the sentences above and for what a command left alone.
    how: {
      queued: "waits for a place",
      connecting: "is at work",
      downloading: "is at work",
      waiting_retry: "is at work",
      verifying: "is at work",
      processing: "is at work",
      needs_attention: "waits for you",
      paused: "is paused",
      stopped: "is stopped",
      completed: "is complete",
      failed: "has failed",
    },
    // What a command did, for whoever listens and does not look.
    done: (label: string, downloads: string) => `${label}: done for ${downloads}.`,
    doneAndLeft: (label: string, downloads: string, left: string) =>
      `${label}: done for ${downloads}, nothing done for ${left}.`,
    // What a command left alone, for everybody.
    left: (label: string, left: string, asked: string) =>
      `${label} did nothing for ${left} of ${asked}:`,
    leftAll: (label: string, downloads: string) => `${label} did nothing for ${downloads}:`,
    leftAs: (name: string, how: string) => `${name} ${how}`,
    leftSeveralAs: (downloads: string, how: string) => `${downloads}: each ${how}`,
    leftBecause: (name: string, reason: string) => `${name}: ${reason}`,
    leftMore: (downloads: string) => `and ${downloads} more`,
    notFound: "is no longer on record",
    failed: (label: string, reason: string) => `${label} could not be carried out. ${reason}`,
    failedOnTheWay: (label: string, downloads: string, reason: string) =>
      `${label} was done for ${downloads} and then could not be carried on. ${reason}`,
    copied: (addresses: string) => `Copied ${addresses} to the clipboard.`,
    notCopied: (reason: string) => `The address could not be copied. ${reason}`,
    dismiss: "Dismiss",
  },
  // Counted things, as they are written: "1 download", "12 downloads".
  counted: {
    downloads: (count: number, written: string) =>
      count === 1 ? "1 download" : `${written} downloads`,
    addresses: (count: number, written: string) =>
      count === 1 ? "1 address" : `${written} addresses`,
    files: (count: number, written: string) => (count === 1 ? "1 file" : `${written} files`),
    links: (count: number, written: string) => (count === 1 ? "1 link" : `${written} links`),
  },
  selection: {
    some: (count: string) => `${count} selected`,
    everything: (count: string) => `All ${count} selected`,
    everythingNotCounted: "All selected",
    selectAll: (count: string) => `Select all ${count}`,
    clear: "Clear selection",
    everythingIsWhole:
      "Everything that is listed is selected as a whole. Clear the selection to choose downloads one by one.",
    tooMany: (most: string) =>
      `No more than ${most} downloads are selected one by one. "Select all" selects everything that is listed, however many there are.`,
  },
  ask: {
    cancel: "Cancel",
    close: "Close",
    counting: "Counting the downloads.",
    // A command for everything that is listed, which says first how many downloads it is for.
    everythingTitle: (label: string, downloads: string) => `${label} ${downloads}?`,
    everythingBody: (label: string) =>
      `These are all the downloads listed here that ${label} does something for.`,
    everythingNone: (label: string) =>
      `${label} does nothing for any download that is listed here.`,
    everythingConfirm: (label: string, downloads: string) => `${label} ${downloads}`,
    // Removing.
    removeTitle: (downloads: string) => `Remove ${downloads} from the list?`,
    removeTitleOne: (name: string) => `Remove ${name} from the list?`,
    removeRecords: (count: number) =>
      count === 1 ? "Its record is taken off the list." : "Their records are taken off the list.",
    removeUnfinished:
      "What was fetched of a download that is not complete is deleted with its record.",
    removeNone: "No download is listed here.",
    deleteFiles: (count: number, written: string) =>
      count === 1
        ? "Also delete the file of the completed download from the disk"
        : `Also delete the files of the ${written} completed downloads from the disk`,
    deleteFilesNote: "Without this, every completed file stays where it is.",
    removeConfirm: (downloads: string) => `Remove ${downloads}`,
    removeAndDeleteConfirm: (downloads: string, files: string) =>
      `Remove ${downloads} and delete ${files}`,
    // Clearing the completed ones.
    clearTitle: (downloads: string) => `Clear ${downloads} from the list?`,
    clearBody:
      "The records of the completed downloads are taken off the list. Their files stay where they are.",
    clearConfirm: (downloads: string) => `Clear ${downloads}`,
    // Moving to another queue (Phase 6, subphase 6F).
    moveTitle: (downloads: string) => `Move ${downloads} to which queue?`,
    moveTitleOne: (name: string) => `Move ${name} to which queue?`,
    moveBody:
      "Each goes to the end of the queue that is chosen. A download at work goes on; one that waits for a place waits in the new queue.",
    moveQueues: "Queue",
    moveConfirm: (downloads: string) => `Move ${downloads}`,
  },
  add: {
    title: "Add a download",
    address: "Address",
    addressNote: "The address of a file, beginning with http or https.",
    addressMissing: "Give the address of a file first.",
    // What a paste or a drop held, where that was not what the dialog is for.
    nothingPasted: "What was pasted holds no http or https address.",
    nothingDropped: "What was dropped holds no http or https address.",
    filesNotRead: (names: string) =>
      `Not read: ${names}. A file is read as text where it is no larger than 4 MiB, sixteen files at a time.`,
    server: {
      heading: "What the server says",
      notAsked:
        "The server is asked about the file when an address is pasted here, or when the field is left.",
      asking: "Asking the server.",
      notSaid: (reason: string) => `The server was asked and gave no answer to go by. ${reason}`,
      name: "Name",
      size: "Size",
      type: "Type",
      parts: "In parts",
      redirects: "Redirects",
      notKnown: "Not known",
      partsYes: "Yes: asked for a part of the file, the server sent that part",
      partsClaimed: "The server says so, and has not been asked for a part",
      partsNo: "No. After a pause the file begins again from its first byte",
      redirected: (count: number, address: string) =>
        count === 1 ? `1, to ${address}` : `${String(count)}, to ${address}`,
      hidesAnExecutable:
        "This name looks like the name of a document and is the name of a program: it has a second ending, and a file with that ending runs when it is opened.",
    },
    onRecord: {
      heading: "This address is on record already",
      reading: "Reading that download.",
      as: (name: string, state: string, added: string) =>
        `It is ${name}: ${state}, added ${added}. Nothing was added.`,
      asNumber: (id: string, reason: string) =>
        `It is download ${id}, whose record could not be read. ${reason} Nothing was added.`,
      show: "Show it in the list",
      again: "Add it again",
    },
    cancel: "Cancel",
    confirm: "Add download",
    adding: "Adding",
    notAdded: (reason: string) => `The download was not added. ${reason}`,
    added: (name: string) => `Added ${name}.`,
  },
  // The Media dialog (Phase 8, subphase 8D; docs/phase-8-plan.md, section 4.7): an address of
  // a page is probed by yt-dlp, and the item is shown with its formats to choose from.
  media: {
    title: "Add media",
    address: "Address of the page",
    addressNote: "The address of a video or an audio page, beginning with http or https.",
    addressMissing: "Give the address of a page first.",
    probe: "Look it up",
    probing: "Looking it up…",
    notServed: "This engine has no media manager.",
    notAcknowledged: "The words of the Media page are acknowledged first.",
    toolMissing: (reason: string) => `yt-dlp is needed. ${reason}`,
    openMediaPage: "Open the Media page",
    notProbed: (reason: string) => `The page could not be looked up. ${reason}`,
    item: {
      heading: "What the page holds",
      notAsked: "The page is looked up when its address is given.",
      title: "Title",
      creator: "Creator",
      duration: "Duration",
      kind: "Kind",
      kinds: { video: "Video", audio: "Audio" },
      source: (extractor: string) => `Found by the ${extractor} extractor.`,
      chapters: (count: string) => `${count} chapters.`,
      thumbnailLater: "The picture is fetched once the item is on record.",
      notKnown: "Not known",
    },
    playlist: {
      heading: "This address is a playlist",
      of: (title: string, count: string) => `${title}: ${count} items.`,
      untitled: (count: string) => `${count} items.`,
      countNotKnown: "Its items are not counted.",
      // Imported on the user's word (subphase 8F): the engine reads every entry, and the
      // Playlists page shows them to choose from.
      importNote:
        "Importing reads every entry of the playlist and lists them on the Playlists page, where they are chosen and queued.",
      import: "Import this playlist",
      importing: "Importing…",
      notImported: (reason: string) => `The playlist was not imported. ${reason}`,
      onRecord: (reason: string) => `${reason} Open the Playlists page to see it.`,
      openPlaylists: "Open the Playlists page",
    },
    formats: {
      heading: "Formats",
      choose: "The format to fetch",
      none: "The source names no format that can be fetched.",
      columns: {
        format: "Format",
        resolution: "Resolution",
        container: "Container",
        codecs: "Codecs",
        size: "Size",
        transfer: "Transferred by",
      },
      shapes: {
        file: "picture and sound",
        video_only: "picture alone (silent)",
        audio_only: "sound alone",
        pair: "picture and sound apart",
      },
      about: (size: string) => `about ${size}`,
      transfers: { native: "this program", delegated: "yt-dlp" },
      needsMerge: "needs FFmpeg: Phase 9",
      cannotBeQueued:
        "This pair of streams would have to be merged, which a later version does with FFmpeg: it cannot be queued yet.",
      audioOnly: "Sound alone, whatever the format",
      best: "The best file, as the source orders them",
    },
    cancel: "Cancel",
    confirm: "Add",
    adding: "Adding",
    notAdded: (reason: string) => `The download was not added. ${reason}`,
    notServedYet:
      "Adding a media item is served by a later version of this program; the engine has been asked and said so.",
    // The engine keeps the fifty items probed most recently for the transfers (subphase 8E):
    // one that was pushed out is looked up again.
    lookedUpAgain: "The look-up has expired: the page is being looked up again. Then add it.",
    // The media of a page a browser offered from the popup of its extension (subphase 8G;
    // docs/phase-8-plan.md, section 4.10): the page is in the field, to be looked up, and the
    // addresses of its media elements are listed, to be added as plain downloads. The offer
    // carries no title of the page (docs/roadmap.md, D150).
    offered: {
      heading: "Found on the page",
      by: (browser: string) => `${browser} offered this page.`,
      addresses: (count: string) =>
        `${count} addresses of media on the page, which can be added as plain downloads:`,
      address: "1 address of media on the page, which can be added as a plain download:",
      none: "No address of media was found on the page. The page itself can be looked up.",
      addPlain: (count: string) => `Add ${count} as plain downloads`,
      addOnePlain: "Add it as a plain download",
      list: "Addresses of media on the page",
    },
  },
  addMany: {
    title: "Add many downloads",
    text: "Addresses",
    textNote:
      "Paste addresses here, or a text that holds them. Every http and https address in it is read.",
    readFile: "Read a text file",
    fileNotRead: (names: string) =>
      `Not read: ${names}. A file is read as text where it is no larger than 4 MiB, sixteen files at a time.`,
    nothingInFile: (names: string) => `No http or https address is in ${names}.`,
    read: (addresses: string) => `${addresses} read.`,
    nothingRead: "No http or https address is in this text.",
    repeated: (addresses: string) => `${addresses} more stood in it a second time.`,
    beyond: (addresses: string, most: string) =>
      `${addresses} more were left out: no more than ${most} are read at once.`,
    check: "Check",
    checkThese: (addresses: string) => `Check ${addresses}`,
    checking: "Checking the addresses. No server is asked.",
    notChecked: (reason: string) => `The addresses could not be checked. ${reason}`,
    checked: (taken: string, refused: string) =>
      `${taken} would be taken, ${refused} would not. No server has been asked.`,
    allTaken: (addresses: string) => `${addresses} would be taken. No server has been asked.`,
    list: "The addresses that were checked",
    wouldBeTaken: "Would be taken",
    tickAll: "Tick all that would be taken",
    untickAll: "Untick all",
    back: "Back",
    add: (downloads: string) => `Add ${downloads}`,
    nothingTicked: "No address is ticked.",
    adding: (done: string, of: string) => `Adding: ${done} of ${of}.`,
    added: (downloads: string) => `Added ${downloads}.`,
    // Phase 7, subphase 7F: links a browser offered through its menu (docs/api.md, 1.19).
    offered: (browser: string, links: string) =>
      `${browser} offered ${links}. Nothing is added until you add it.`,
    // Phase 8, subphase 8G: the addresses of media found on a page, from the Media dialog.
    offeredMedia: (browser: string, addresses: string) =>
      `${browser} found ${addresses} of media on the page. Nothing is added until you add it.`,
    notAllAdded: (downloads: string, addresses: string) =>
      `Added ${downloads}. ${addresses} not added:`,
    stopped: (reason: string, addresses: string) =>
      `The engine could not be asked on. ${reason} ${addresses} not asked for.`,
    close: "Close",
  },
  folder: {
    label: "Folder",
    choose: "Choose",
    chooseLabel: "Choose a folder",
    // What the system's dialog is called.
    chooseTitle: "Choose the folder for downloads",
    proposal:
      "This folder is a proposal: it is the one this system names for your downloads. Nothing goes into it unless you add a download with it.",
    none: "No folder has been chosen for downloads yet. Type one, or choose one.",
    missing: "Give the folder the file goes into first.",
    remember: "Use this folder for the downloads that follow",
    notChosen: (reason: string) => `A folder could not be chosen. ${reason}`,
    notRemembered: (reason: string) =>
      `The folder could not be made the folder for downloads, and nothing was added. ${reason}`,
  },
  options: {
    more: "More options",
    name: "Name of the file",
    nameNote: "Left empty, the server's proposal decides, or the address.",
    conflict: "If a file of that name is there",
    conflictOptions: {
      ask: "Ask me",
      rename: "Give the new file another name",
      overwrite: "Write over the file that is there",
      skip: "Leave that file, and stop",
    },
    priority: "Priority",
    priorityOptions: {
      low: "Low",
      normal: "Normal",
      high: "High",
    },
    connections: "Connections at most",
    connectionsNote: (most: string) => `1 to ${most}. Left empty: as many as the mode allows.`,
    connectionsWrong: (most: string) =>
      `The most connections is a whole number from 1 to ${most}, or nothing.`,
    sizeCap: "Stop if the file grows beyond (MiB)",
    sizeCapNote: "Left empty: no limit.",
    sizeCapWrong: "The limit is a whole number of mebibytes, 1 or more, or nothing.",
    referrer: "The page the address was found on",
    digest: "Digest the file must have",
    digestNote:
      "The name of the algorithm, a colon and the digest, as in sha-256:0f3a. The algorithms are sha-512, sha-256, sha-1, md5, crc32c and crc32.",
    checksumText: "Or the text of a checksum file",
    checksumTextNote: "The engine finds the line for the file in it.",
    checksumTextForMany: "The text of a checksum file",
    checksumTextForManyNote:
      "The engine finds the line for each file in it. An address it has no line for is not taken.",
    digestOrText: "Give a digest or the text of a checksum file, not both.",
    signIn: "For a server that asks who you are",
    user: "User",
    password: "Password",
    signInNote:
      "They go to the engine with this request. This window keeps neither, and is told to remember neither.",
    startPaused: "Put it on record paused",
    startPausedMany: "Put them on record paused",
    // Phase 6, subphase 6F: the limit of the download's own, and the checksum file fetched.
    speedLimit: "Speed limit of this download",
    speedLimitMany: "Speed limit of each download",
    speedLimitNote: "Left empty: what its queue and the limit for everything allow.",
    speedLimitWrong: "The speed limit is a number above zero, or nothing.",
    fetchChecksum: "Fetch a checksum file",
    fetchChecksumAddress: "Address of the checksum file",
    fetchChecksumNote:
      "The engine fetches the text and shows it here; nothing is added by it. The text is at most 64 KiB.",
    fetching: "Fetching…",
    fetched: (bytes: string) => `Fetched ${bytes} of text.`,
    notFetched: (reason: string) => `The checksum file could not be fetched. ${reason}`,
    fetchAddressMissing: "Give the address of the checksum file first.",
  },
  // The queue and the category a download is given (Phase 6, subphase 6F).
  sorting: {
    heading: "Queue and category",
    queue: "Queue",
    defaultQueue: (name: string) => `${name} (the default queue)`,
    category: "Category",
    asTheEngineDecides: "As the name or the kind of the file decides",
    proposed: (name: string) => `Proposed by the name or the kind of the file: ${name}.`,
    noneProposed: "No category matches the name or the kind of the file.",
    folderOfCategory: (name: string) =>
      `This is the folder of the category ${name}. Type or choose another to put the file elsewhere.`,
    queuesNotServed: "This engine serves no queues: every download goes into the one line.",
    categoriesNotServed: "This engine serves no categories.",
  },
  said: {
    // What is said of a download somebody follows when it changes its state.
    state: (name: string, state: string) => `${name}: ${state}`,
    states: (downloads: string, parts: string) => `${downloads} changed their state: ${parts}`,
    statePart: (count: string, state: string) => `${count} ${state}`,
    label: "What happened",
  },
  status: {
    downloads: (atWork: number, waiting: number) => `${atWork} at work, ${waiting} waiting`,
    notCounted: (reason: string) => `Downloads not counted. ${reason}`,
    mode: (name: string) => `${name} mode`,
    // The limit in force (Phase 6, subphase 6F), and the button beside it.
    limit: (rate: string) => `Limit ${rate}`,
    limitHeldBy: (rate: string, schedule: string) =>
      `Limit ${rate}, held by the schedule ${schedule}`,
    limitOff: "Limit off",
    limitOn: (rate: string) => `Limit on (${rate})`,
    turnLimitOff: "Turn the speed limit off",
    turnLimitOn: (rate: string) => `Turn the speed limit on again (${rate})`,
    setALimit: "Set a speed limit…",
    limitHeld:
      "A schedule holds the limit while its window lasts. The limit of the settings holds again when the window ends.",
    limitNotChanged: (reason: string) => `The limit could not be changed. ${reason}`,
    connecting: "Engine: connecting",
    connected: (version: string, protocol: number) =>
      `Engine: connected, version ${version}, protocol ${protocol}`,
    unavailable: (message: string) => `Engine: unavailable. ${message}`,
    // Phase 7 (docs/roadmap.md, D117): an engine of another version serves the endpoint, and is
    // never shut down from under its downloads.
    anotherProtocol:
      "An engine of another version is running and cannot serve this program. It is left to finish its work; this program starts its own engine once that one has ended.",
  },
  settings: {
    title: "Settings",
    pages: "Pages of the settings",
    pageNames: {
      general: "General",
      downloads: "Downloads",
      connections: "Connections",
      queues: "Queues",
      schedules: "Schedules",
      categories: "Categories",
      browsers: "Browsers",
      media: "Media",
      playlists: "Playlists",
      resources: "Resources",
      storage: "Storage",
      advanced: "Advanced",
    },
    general: "General",
    theme: "Theme",
    themeOptions: {
      system: "Follow the system",
      light: "Light",
      dark: "Dark",
    },
    closeButton: "When the window is closed",
    closeButtonOptions: {
      tray: "Keep running in the tray",
      quit: "Quit the application",
    },
    // Phase 7 (docs/roadmap.md, D117): the engine is a program of its own, and can outlive this one.
    background: "Keep downloading after the program is quit",
    backgroundNote:
      "Quitting then offers to leave the engine at work. It ends by itself when it has nothing more to do, and the tray's menu can stop it.",
    close: "Close",
    save: "Save",
    saving: "Saving…",
    saved: "Saved.",
    loading: "Settings are not available until the engine has answered.",
    noEngine:
      "This program has no download engine, so it has nothing to set here. The engine is part of the built program.",
    saveFailed: (message: string) => `The change could not be saved. ${message}`,
    refused: (message: string) => `Not saved. ${message}`,
    folder: {
      heading: "Folder for downloads",
      field: "Folder",
      choose: "Choose…",
      chooseTitle: "Choose the folder for downloads",
      clear: "Have no default folder",
      current: (folder: string) =>
        `A download that names no folder of its own goes into ${folder}.`,
      none: "No folder is set: each download names its own, and the dialog that adds proposes one.",
      empty: "Type or choose a folder first.",
      save: "Save the folder",
    },
    changedSource: "When the source of a partly downloaded file has changed",
    changedSourceOptions: {
      start_over: "Start the download over",
      ask: "Keep what was downloaded and ask me",
    },
    activeDownloads: "Downloads at work at once",
    connectionsPerDownload: "Connections of one download",
    asTheModeAllows: (count: number) => `As many as the mode allows (${String(count)})`,
    ceiling: {
      ofTheMode: (count: number) => `As many as the mode allows: ${String(count)}.`,
      ofYourOwn: (count: number) => `No more than ${String(count)}, by your setting.`,
      field: (what: string) => `${what}, at most`,
      save: (what: string) => `Save: ${what.toLowerCase()}`,
      empty: (most: number) => `Type a number from 1 to ${String(most)} first.`,
    },
    aboveTheMode: (count: number) =>
      `The mode allows ${String(count)}. A higher number here has no effect until another mode is chosen.`,
    proxy: {
      heading: "Proxy",
      options: {
        system: "Use the system's proxy setting",
        none: "No proxy",
        named: "Use this proxy",
      },
      address: "Address of the proxy",
      // The interface names no address as it is written (`cargo xtask check-architecture`).
      addressHelp: `Its kind, host and port, as in ${["http", "//proxy.example:3128"].join(":")}. The kind is http, https or socks5.`,
      exceptions: "Reached without the proxy",
      exceptionsHelp:
        "Host names, separated by commas. Leave empty to send everything through the proxy.",
      user: "User for the proxy",
      password: "Password for the proxy",
      signInHelp:
        "Leave both empty to keep what is stored. The password is sent to the engine when you save, and is not shown again.",
      stored: "A sign-in is stored for this proxy. It is not shown.",
      notStored: "No sign-in is stored for this proxy.",
      removeSignIn: "Remove the stored sign-in",
      save: "Save the proxy",
      addressMissing: "Type the address of the proxy first.",
      current: (address: string) => `Downloads go through ${address}.`,
    },
    mode: "Resource mode",
    modeOptions: {
      economy: "Economy",
      balanced: "Balanced",
      performance: "Performance",
    },
    modeNotes: {
      economy: "As little of the computer as a download can do with.",
      balanced: "More connections where they make a download faster.",
      performance: "More connections for smaller gains, within the ceilings below.",
    },
    modeTable: "What each mode allows",
    modeColumns: {
      mode: "Mode",
      activeDownloads: "Downloads at once",
      connectionsPerDownload: "Connections of one",
      connectionsInAll: "Connections in all",
      buffer: "Memory for file data",
      checkpoint: "Progress saved every",
      processor: "Processor, at most",
    },
    seconds: (count: number) => `${String(count)} s`,
    percentOfOne: (count: number) => `${String(count)} % of one`,
    // The resource monitor (Phase 10, subphase 10A; docs/phase-10-plan.md, section 4.1): a
    // fold of the Resources page, which follows the engine's samples while it is open and the
    // window can be seen, and asks for nothing otherwise.
    monitor: {
      heading: "Monitor",
      note: "While this is open, the engine is asked for one sample a second of what its process costs and what it is busy with; nothing is sampled while it is closed or the window cannot be seen.",
      waiting: "Waiting for the first sample.",
      hidden: "The window cannot be seen: no sample is asked for until it is back.",
      table: "The engine at this moment",
      columns: { what: "What", now: "Now" },
      rows: {
        processor: "Processor, of one",
        memory: "Memory, private",
        memoryPeak: "Memory, the most",
        systemMemory: "Memory of the machine, free of all",
        network: "Arriving over the downloads",
        read: "Read by the process",
        written: "Written by the process",
        pool: "Buffer pool, blocks out of the most",
        poolBytes: "Buffer pool, bytes of the cap",
        connections: "Connections",
        downloads: "Downloads at work, waiting",
        jobs: "Jobs of FFmpeg",
        runtime: "Worker threads, tasks alive",
        gpu: "Graphics processor",
      },
      notYet: "not over a second yet",
      notSaid: "not said by the system",
      unavailable: "unavailable",
      percent: (tenths: number) => `${(tenths / 10).toFixed(1)} %`,
      pair: (one: string, other: string) => `${one}, ${other}`,
      ofAll: (part: string, whole: string) => `${part} of ${whole}`,
      history: "Processor over the last samples, newest last",
      historyNone: "No history yet.",
    },
    history: {
      heading: "History of the downloads",
      days: "Keep entries for this many days",
      entries: "Keep at most this many entries",
      note: "The history is cut to this when the engine starts. The downloads themselves stay on the list.",
      save: "Save the history",
    },
    snapshots: "Make a copy of the database once a day, when the engine starts",
    snapshotsNote:
      "The three newest copies are kept beside the database. A change holds from the next start.",
    // The copies put back (Phase 11, subphase 11D; docs/phase-11-plan.md, section 4.6): the
    // question is asked first, and the engine moves nothing while it runs.
    restore: {
      heading: "Copies on record",
      intro:
        "A copy is the list of downloads and the settings as they were at a moment. One can be put in the database's place at the next start of the engine: the database of now is moved aside beside the copies, not deleted, and downloaded files stay where they are.",
      notServed: "This engine keeps no copies to put back.",
      reading: "Reading the copies…",
      notRead: (reason: string) => `The copies could not be read. ${reason}`,
      none: "No copy is on record. One is made once a day when the engine starts, while the box above is ticked.",
      list: "Copies, newest first",
      entry: (moment: string, size: string) => `${moment}, ${size}`,
      ofTheMovedAside: "of the database that was moved aside",
      putBack: (moment: string) => `Put back the copy of ${moment}`,
      question: (moment: string) =>
        `Put the copy of ${moment} in the database's place at the next start of the engine? The list of downloads and the settings go back to that moment; what was added since is in the database of now, which is moved aside beside the copies and not deleted. Downloaded files stay where they are. The engine refuses while a download is at work.`,
      confirm: "Yes, at the next start",
      cancel: "No, keep the database",
      pending: (moment: string) =>
        `At the next start of the engine, the copy of ${moment} is put in the database's place.`,
      withdraw: "Keep the database as it is",
      asked: (moment: string) => `The copy of ${moment} will be put back at the next start.`,
      withdrawn: "The database stays as it is.",
      refused: (reason: string) => `Not done. ${reason}`,
      movedAsideOffer: (moment: string) =>
        `The engine could not read its database when it started and moved it aside; the list and the settings it runs on are new and empty. The newest copy of the earlier database is of ${moment}: put back at the next start, the list of downloads and the settings go on from there.`,
      restoredNote: (moment: string, replaced: string | undefined) =>
        replaced === undefined
          ? `At this start the copy of ${moment} was put in the database's place; there was no database to move aside.`
          : `At this start the copy of ${moment} was put in the database's place. The database of before is at ${replaced}.`,
      notRestoredNote: (snapshot: string, problem: string) =>
        `At this start the copy ${snapshot} was not put in the database's place: ${problem} The database is as it was.`,
      noDatabaseReplaced: "none was there to move aside",
    },
    // The limit for everything (Phase 6, subphase 6F; docs/phase-6-plan.md, section 4.4).
    limit: {
      heading: "Speed limit for everything",
      none: "No limit: every download takes what its queue and its connections allow.",
      ofYourOwn: (rate: string) => `At most ${rate} for all downloads together, by your setting.`,
      field: "At most",
      unit: "Unit of the limit",
      save: "Save the speed limit",
      clear: "No limit",
      empty: "Type a number first, at least 8 KiB/s.",
      note: "A queue and a download can have a limit of their own below this one. A schedule can hold another limit in its place while its window lasts; the status bar says which is in force.",
      notServed: "This engine serves no speed limits.",
    },
    // Shared by the pages of the queues, the schedules and the categories.
    records: {
      reading: "Reading…",
      notRead: (reason: string) => `Could not be read. ${reason}`,
      add: "Add",
      remove: "Remove",
      removing: "Removing…",
      removed: "Removed.",
      notRemoved: (reason: string) => `Not removed. ${reason}`,
      name: "Name",
      nameMissing: "Type a name first.",
      cancel: "Cancel",
      idle: "Idle",
      running: "Running",
    },
    queues: {
      notServed: "This engine serves no queues.",
      intro:
        "A download goes into a queue when it is added, and waits there for a place. Queues share the places the mode allows by priority, in turns among equals, and each running queue gets at least one place.",
      none: "No queue is on record.",
      defaultQueue:
        "The queue a download goes into that names none. It cannot be disabled or removed.",
      counts: (waiting: string, active: string, all: string) =>
        `${waiting} waiting, ${active} at work, ${all} in all`,
      priority: "Priority",
      priorities: { low: "Low", normal: "Normal", high: "High" },
      ceiling: "Downloads at work at once, at most",
      ceilingNote: (most: string) =>
        `From 1 to ${most}. The mode's ceiling and your own on all downloads hold above it.`,
      limit: "Speed limit of the queue",
      limitNote: "For the queue's downloads together. Leave empty for none.",
      enabled: "Enabled",
      enabledNote:
        "A queue that is not enabled hands nothing to the engine and keeps its downloads.",
      start: "Start",
      stop: "Stop",
      stopNote:
        "Stopping takes the queue's downloads at work out of their places; they wait until it is started.",
      save: (name: string) => `Save the queue ${name}`,
      removeTitle: (name: string) => `Remove the queue ${name}?`,
      removeHolds: (count: string) =>
        `The queue holds ${count}. Choose the queue they go to, at its end.`,
      removeEmpty: "The queue holds no download.",
      moveTo: "Move its downloads to",
      addHeading: "Add a queue",
      addNote:
        "A new queue is enabled and running, with the normal priority and the ceiling of the mode, until it is changed here.",
    },
    schedules: {
      notServed: "This engine serves no schedules.",
      intro:
        "A schedule starts its queues at its start and stops them at its stop, and holds a speed limit or a mode while its window lasts. It fires only while this program runs.",
      none: "No schedule is on record.",
      start: "Start",
      startNote:
        "The time of day as HH:MM; for a schedule that fires once, the day and the time as YYYY-MM-DD HH:MM.",
      stop: "Stop",
      stopNote:
        "Leave empty for a window without a stop: it ends when the schedule's queues have nothing left to do. That is when the end of the window fires and, where it is chosen, the program quits.",
      startsNow:
        "Starts now: the start has passed today and the window is open, so the schedule fires as soon as it is saved.",
      recurrence: "Fires",
      recurrences: { once: "Once", daily: "Every day", weekly: "On these days" },
      days: {
        monday: "Monday",
        tuesday: "Tuesday",
        wednesday: "Wednesday",
        thursday: "Thursday",
        friday: "Friday",
        saturday: "Saturday",
        sunday: "Sunday",
      },
      queues: "Queues it starts and stops",
      queuesNone: "Choose at least one queue.",
      limit: "Speed limit while the window lasts",
      limitNote: "In the place of the limit of the settings. Leave empty to hold none.",
      mode: "Mode while the window lasts",
      modeAsSet: "As the settings have it",
      onComplete: "When the window ends with nothing left",
      onCompleteOptions: { none: "Nothing", quit_app: "Quit the program" },
      notOffered: "Sleep and shutdown are not offered until the installer brings them.",
      enabled: "Enabled",
      nextStart: (moment: string) => `Next start: ${moment}`,
      nextStop: (moment: string) => `Next stop: ${moment}`,
      nextNone: "Does not fire again: it is disabled, or it has fired for good.",
      lastStart: (moment: string) => `Last start: ${moment}`,
      save: (name: string) => `Save the schedule ${name}`,
      removeTitle: (name: string) => `Remove the schedule ${name}?`,
      removeBody: "What it holds in force at this moment is let go of.",
      addHeading: "Add a schedule",
      startMissing: "Type a start first.",
      startWrong:
        "The start is not a time: write it as HH:MM, or as YYYY-MM-DD HH:MM for a schedule that fires once.",
      stopWrong: "The stop is not a time: write it as the start is written.",
      daysMissing: "Choose at least one day.",
    },
    categories: {
      notServed: "This engine serves no categories.",
      intro:
        "A download is sorted into a category when it is added, by the ending of its name, else by the kind the server states. The category gives it a folder, a rule for its name and what to do when a file of that name is there, where the download names none of its own. Nothing is moved or renamed after the first byte is on the disk.",
      none: "No category is on record.",
      builtIn: "Came with the program. It can be changed and not removed.",
      folder: "Folder",
      folderNote: "Leave empty for the folder of the settings.",
      choose: "Choose…",
      chooseTitle: (name: string) => `Choose the folder for ${name}`,
      extensions: "Endings of file names",
      extensionsNote:
        "Separated by spaces, without the dot: pdf epub. An ending belongs to one category.",
      kinds: "Kinds the server may state",
      kindsNote:
        "Separated by spaces: video/ application/pdf. A kind that ends with a slash matches its whole family.",
      rule: "Rule for the name",
      ruleNote:
        "Leave empty to keep the name. Fields in braces: {name} the name it would have, {stem} and {ext} its two parts, {host} the host of the address, {date} the day it was added.",
      policy: "When a file of that name is there",
      policyOptions: {
        inherit: "What the download would do anyway",
        ask: "Stop and ask",
        rename: "Give the new file another name",
        overwrite: "Replace the file",
        skip: "Skip the download",
      },
      save: (name: string) => `Save the category ${name}`,
      removeTitle: (name: string) => `Remove the category ${name}?`,
      removeBody: "Its downloads keep their folders and have no category any more.",
      addHeading: "Add a category",
    },
    // Phase 7, subphase 7F (docs/phase-7-plan.md, sections 4.9 and 16; docs/api.md, 1.19 and 1.20).
    browsers: {
      notServed: "This engine takes no downloads from a browser.",
      intro:
        "The extension Packetloom Download Manager hands the downloads a browser begins to this program, through a small program of its own, the bridge. A browser starts the bridge only once it is registered with it here, and a download stays with the browser unless this program has its file a second later.",
      capture: "Take over downloads that a browser begins",
      captureNote: "Off, every download stays with the browser.",
      rulesHeading: "Which downloads are taken",
      fileTypes: "Endings of file names",
      fileTypesNote:
        "Separated by spaces, without the dot: zip iso exe. Leave empty to take every kind.",
      minSize: "Smallest file taken, in MiB",
      minSizeNote:
        "Leave empty to take every size. A download whose size the browser does not know is taken.",
      minSizeWrong: "The smallest size is not a number of MiB.",
      sites: "Sites whose downloads stay with the browser",
      sitesNote: "Host names, separated by spaces: example.org covers files.example.org too.",
      saveRules: "Save the rules",
      minSizeNow: (size: string) => `Smaller files stay with the browser: below ${size}.`,
      privateWindows: "Also from private windows",
      privateWindowsNote: "Off, a download of a private window stays with the browser.",
      localNetwork: "Also from this computer and the local network (opt-in)",
      localNetworkNote:
        "Off, a download from an address of this computer or of the local network stays with the browser: this program would ask you before it reached such an address, and a download that is handed over has a second to be taken. On, every download a browser begins is taken there without the question, as if you had answered yes. The other rules for addresses stay in force.",
      registration: "The browsers of this computer",
      reading: "Looking for the browsers of this computer…",
      notRead: (reason: string) => `It could not be read which browsers are registered. ${reason}`,
      names: {
        chrome: "Google Chrome",
        edge: "Microsoft Edge",
        brave: "Brave",
        firefox: "Mozilla Firefox",
        other: "Another browser",
      },
      notFound: "Not found on this computer.",
      braveShares:
        "On Windows Brave reads what is registered for Google Chrome: the two are registered and removed together.",
      registered: "Registered: the extension can reach this program.",
      registeredNotFound: "Registered, though this browser is not found on this computer.",
      notRegistered: "Not registered: the extension cannot reach this program.",
      other: (path: string) =>
        `Registered for another copy of this program, or for this one before it was moved: ${path}`,
      register: (browser: string) => `Register with ${browser}`,
      unregister: (browser: string) => `Remove from ${browser}`,
      registerShort: "Register",
      unregisterShort: "Remove",
      registering: (browser: string) => `Registering with ${browser}…`,
      unregistering: (browser: string) => `Removing from ${browser}…`,
      nowRegistered: (browser: string) => `Registered with ${browser}.`,
      nowUnregistered: (browser: string) => `Removed from ${browser}.`,
      refused: (browser: string, reason: string) => `${browser}: ${reason}`,
      bridge: (path: string) => `The bridge the browsers start: ${path}`,
      bridgeMissing: (path: string) =>
        `The bridge is not where it belongs, beside this program (${path}): no browser can be registered.`,
      bridgeNone:
        "This engine registers with no browser: it was started without a bridge beside it.",
      extensions: (folder: string) =>
        `The extension is in no store yet. To load it, open the page of the browser's extensions, switch on its developer mode, and load the folder named for your browser in ${folder}.`,
      extensionsNone:
        "This copy of the program has no packages of the extension beside it: they are built with it, into apps/browser-extension/dist.",
    },
    // Phase 8, subphase 8C (docs/phase-8-plan.md, sections 2.13 and 4.4): the tools of the media
    // manager, and the words of the Media page.
    media: {
      notServed: "This engine has no media manager.",
      acknowledgementHeading: "What the media features are for",
      acknowledgement:
        "Packetloom's media features are for content you have the right to download: your own uploads, openly licensed or public-domain material, and sources that permit downloading. Packetloom does not check rights and cannot: you are responsible for having the right or the permission to download or copy whatever you fetch with it. DRM-protected streams are not supported.",
      understand: "I understand",
      acknowledgedOn: (date: string) => `Acknowledged on ${date}.`,
      runtime: "JavaScript runtime for yt-dlp",
      runtimes: {
        auto: "The first found: Deno, then Node, then QuickJS",
        deno: "Deno",
        node: "Node",
        quickjs: "QuickJS",
      },
      runtimeNote:
        "yt-dlp solves the challenges of some sources with a JavaScript runtime. Deno runs them without access to files, the network or the environment; it is the one this program fetches.",
      playlistPolicy: "Playlists are queued as",
      policies: {
        best_file: "The best file of each item",
        audio_only: "Audio alone",
      },
      proxyNote:
        "The proxy of the settings has a sign-in, which is never given to a tool: a probe or a transfer by yt-dlp is refused while that proxy is set. The tools are fetched through the proxy all the same.",
      toolsHeading: "The tools",
      toolsIntro:
        "None of these programs is part of Packetloom. On your click, one is fetched from its project's own release page, checked against the digest the project published, kept in the folder below, and run as a separate program. FFmpeg and FFprobe come as one download, into one folder: removing either removes both.",
      sharedFolder: (other: string) =>
        `Fetched with ${other} into one folder: removing it removes ${other} with it.`,
      reading: "Looking for the tools…",
      notRead: (reason: string) => `The tools could not be listed. ${reason}`,
      names: {
        yt_dlp: "yt-dlp",
        js_runtime: "JavaScript runtime",
        ffmpeg: "FFmpeg",
        ffprobe: "FFprobe",
      },
      sources: {
        fetched: "fetched by this program",
        own: "your own copy",
        path: "found on your PATH",
      },
      runtimeNames: {
        deno: "Deno",
        node: "Node",
        quickjs: "QuickJS",
      },
      notFound: "Not found.",
      found: (version: string, how: string) =>
        `Version ${version}${how === "" ? "" : ` (${how})`}.`,
      tooOld: "Too old for this program: it is not used.",
      at: (path: string) => `At ${path}`,
      pinned: (version: string, size: string) =>
        `This program fetches version ${version} (${size}) on request.`,
      pinnedLater: (version: string) =>
        `Version ${version} is pinned for a later version of this program, which will fetch it.`,
      progress: (version: string, bytes: string, total: string | null) =>
        total === null
          ? `Fetching ${version}: ${bytes}…`
          : `Fetching ${version}: ${bytes} of ${total}…`,
      install: (version: string) => `Install ${version}`,
      remove: (version: string) => `Remove ${version}`,
      check: "Check for a newer version",
      newer: (version: string) => `A newer release is out: ${version}.`,
      latestAlready: (version: string) => `The latest release is ${version}; nothing newer is out.`,
      checkFailed: (reason: string) => `The release page could not be asked. ${reason}`,
      ownPath: (tool: string) => `Use my own copy of ${tool}: its full path`,
      ownPathHint: "C:\\Tools\\…",
      useOwn: "Use this copy",
      forgetOwn: "Forget my copy",
      fetching: (tool: string) => `Fetching ${tool}…`,
      fetched: (tool: string) => `${tool} was fetched and checked.`,
      removing: (tool: string) => `Removing ${tool}…`,
      removed: (tool: string) => `${tool} was removed.`,
      judging: (tool: string) => `Asking your copy of ${tool} for its version…`,
      nowOwn: (tool: string) => `Your copy of ${tool} is in use.`,
      forgetting: (tool: string) => `Forgetting your copy of ${tool}…`,
      forgotten: (tool: string) => `Your copy of ${tool} is no longer named.`,
      refused: (tool: string, reason: string) => `${tool}: ${reason}`,
      folder: (path: string, size: string) => `The tools folder: ${path} (${size}).`,
      // The jobs of FFmpeg (Phase 9, subphase 9C; docs/phase-9-plan.md, section 4.7): the
      // queued and the running ones, each with a cancel, and the last that ended.
      jobs: {
        heading: "Jobs",
        intro:
          "What FFmpeg is doing for Packetloom: the merge of a pair of streams after its transfer, and what Convert… in the details of a download asks for.",
        reading: "Asking for the jobs…",
        notRead: (reason: string) => `The jobs could not be listed. ${reason}`,
        none: "No job is queued or running, and none has ended yet.",
        atWork: "Queued and running",
        ended: "Ended",
        line: (kind: string, state: string, download: string) =>
          `${kind}, ${state} · download ${download}`,
        percent: (percent: string) => `${percent}`,
        output: (name: string) => `→ ${name}`,
        error: (reason: string) => `Failed: ${reason}`,
        cancel: "Cancel",
        cancelled: (number: string) => `Job ${number} was cancelled.`,
        cancelFailed: (reason: string) => `The job could not be cancelled. ${reason}`,
      },
    },
    // The Playlists page (Phase 8, subphase 8F; docs/phase-8-plan.md, section 4.9): the
    // playlists on record, the items of one to choose from, and the line that queues them.
    playlists: {
      notServed: "This engine has no media manager.",
      notAcknowledged:
        "The words of the Media page are acknowledged first: the Media page has them.",
      intro:
        "A playlist is imported from the Add media dialog, by the address of its page. Its items are listed here to choose from; the selection is queued in the playlist's order, one item at a time, each looked up by yt-dlp as it comes up.",
      policy: "Each item is queued as",
      policies: {
        best_file: "The best file of the item",
        audio_only: "Audio alone",
      },
      listHeading: "Playlists on record",
      reading: "Reading the playlists…",
      notRead: (reason: string) => `The playlists could not be read. ${reason}`,
      none: "No playlist is on record.",
      untitled: "Untitled playlist",
      counts: (
        items: string,
        selected: string,
        completed: string,
        failed: string,
        queued: string,
      ) =>
        `${items} items: ${selected} selected, ${completed} completed, ${queued} queued, ${failed} failed or gone`,
      imported: (date: string) => `Imported ${date}`,
      refreshed: (date: string) => `refreshed ${date}`,
      itemsHeading: (title: string) => `Items of ${title}`,
      itemsReading: "Reading the items…",
      itemsNotRead: (reason: string) => `The items could not be read. ${reason}`,
      noItems: "The source listed no item.",
      window: (from: string, to: string, total: string) => `Items ${from} to ${to} of ${total}`,
      earlier: "Earlier items",
      later: "Later items",
      select: (title: string) => `Select ${title}`,
      selectAll: "Select all",
      selectNone: "Select none",
      queue: "Queue the selection",
      queueNote:
        "The selected items that are new are looked up and queued one after another, into the folder of the settings or of their category, taking the next free name where a file of the same name is there. Each look-up starts yt-dlp once.",
      refresh: "Refresh from the source",
      remove: "Remove the playlist",
      removeNote: "The downloads made of its items stay.",
      states: {
        new: "New",
        queued: "Queued",
        completed: "Completed",
        failed: "Failed",
        unavailable: "No longer listed",
      },
      download: (id: string) => `download ${id}`,
      // Why an item failed (Phase 11, subphase 11D): the code of the refusal and its words.
      failure: (code: string, detail: string | undefined) =>
        detail === undefined ? code : `${code}: ${detail}`,
      duration: (shown: string) => `Duration ${shown}`,
      queued: (title: string) => `The selection of ${title} is being queued.`,
      refreshing: "Refreshing…",
      refreshedSaid: (title: string) => `${title} was refreshed from its source.`,
      removed: (title: string) => `${title} was removed.`,
      refused: (reason: string) => `Refused: ${reason}`,
    },
  },
  diagnostics: {
    heading: "Diagnostics",
    waiting: "Waiting for the engine.",
    unavailable: (message: string) => `The engine could not be reached. ${message}`,
    engineVersion: "Engine version",
    interfaceVersion: "Interface version",
    protocol: "Protocol version",
    capabilities: "Capabilities",
    noCapabilities: "None",
    downloadEngine: "Download engine",
    // Since Phase 7 the engine is a program of its own, which this one starts beside itself.
    downloadEnginePresent: "A program of its own, running beside this one",
    downloadEngineAbsent: "Runs no downloads",
    mode: "Resource mode",
    modes: {
      economy: "Economy",
      balanced: "Balanced",
      performance: "Performance",
    },
    credentials: "Sign-ins of downloads",
    credentialsKept: "Stored on this computer, sealed for your user account",
    credentialsNotKept: "Not stored on this system: held in memory until the engine stops",
    schemaVersion: "Database schema version",
    dataFolder: "Data folder",
    logsFolder: "Logs folder",
    cacheFolder: "Cache folder",
    databaseFile: "Database file",
    databaseMovedAside: "Earlier database, moved aside",
    databaseMovedAsideNote:
      "The engine could not read its database when it started. It moved the file aside and runs on a new, empty one: the earlier list of downloads and the earlier settings are not in use. Downloaded files are where they were. The Storage page lists the copies of the earlier database, if there are any, to go on from.",
    databaseRestored: "Copy put in the database's place at this start",
    databaseReplaced: "Database of before, moved aside",
    databaseNotRestored: "Copy that was not put in the database's place",
    databaseRestoredNote:
      "At this start the engine put a copy of the database in its place, as asked on the Storage page. The list of downloads and the settings are those of the copy's moment; the database of before is beside it, not deleted. Downloaded files are where they were.",
    databaseNotRestoredNote: (problem: string) =>
      `A copy was asked for at this start and was not put in the database's place: ${problem} The database is as it was.`,
    localOnly:
      "These are the application's own files. They stay on this computer. Downloaded files are separate and go to the folder you choose.",
    reloadHeading: "This window",
    reloadNote:
      "If this window shows something that is out of date, its page can be loaded again. The engine is not stopped for it, and downloads go on.",
    reload: "Load the interface again",
    reloadFailed: (message: string) => `The interface could not be loaded again. ${message}`,
  },
} as const;
