// Huddle page: joins the Amazon Chime meeting that Slack's `rooms.join` returned.
// The join data is a credential: never log it (the SDK logger is off).
import {
  ConsoleLogger,
  DefaultBrowserBehavior,
  DefaultDeviceController,
  DefaultMeetingSession,
  LogLevel,
  MeetingSessionConfiguration,
  MeetingSessionStatusCode,
} from "amazon-chime-sdk-js";

const $ = (id) => document.getElementById(id);
const post = (message) => window.ipc.postMessage(JSON.stringify(message));
const fail = (where, error) =>
  post({ type: "error", message: `${where}: ${error?.name ?? ""} ${error?.message ?? error}` });

let av = null;
let selfId = null;
let connected = false;
let muted = false;
let deafened = false;
let camera = false;
const people = new Map(); // attendee id -> {user, level, muted}

function sendState() {
  const participants = [...people].map(([id, p]) => ({ id, self: id === selfId, ...p }));
  post({ type: "state", connected, muted, deafened, camera, participants });
  $("status").textContent = connected ? `${participants.length} dans le huddle` : "Connexion…";
  $("mic").textContent = muted ? "Activer le micro" : "Couper le micro";
  $("cam").textContent = camera ? "Couper la caméra" : "Caméra";
}

function tile(id) {
  let video = document.querySelector(`video[data-tile="${id}"]`);
  if (!video) {
    video = document.createElement("video");
    video.dataset.tile = id;
    video.playsInline = true;
    video.muted = true;
    $("tiles").append(video);
  }
  return video;
}

async function start(join) {
  try {
    const logger = new ConsoleLogger("huddle", LogLevel.OFF);
    const session = new DefaultMeetingSession(
      new MeetingSessionConfiguration(join.meeting, join.attendee),
      logger,
      new DefaultDeviceController(logger),
    );
    av = session.audioVideo;
    selfId = join.attendee.AttendeeId;

    av.realtimeSubscribeToAttendeeIdPresence((id, present, externalUserId) => {
      if (id.includes("#content")) return;
      if (!present) {
        people.delete(id);
        av?.realtimeUnsubscribeFromVolumeIndicator(id);
        return;
      }
      people.set(id, { user: externalUserId ?? id, level: 0, muted: false });
      av.realtimeSubscribeToVolumeIndicator(id, (_, volume, isMuted) => {
        const person = people.get(id);
        if (!person) return;
        if (volume !== null) person.level = volume;
        if (isMuted !== null) person.muted = isMuted;
      });
    });

    av.addObserver({
      audioVideoDidStart: () => {
        connected = true;
        sendState();
      },
      audioVideoDidStop: (status) => {
        connected = false;
        // `av` is cleared first when the user leaves; anything else is shown.
        const code = status.statusCode();
        post({
          type: "ended",
          reason: av === null ? "left" : `${MeetingSessionStatusCode[code]} (${code})`,
        });
      },
      videoTileDidUpdate: (state) => {
        if (state.tileId !== null && state.boundAttendeeId) {
          av?.bindVideoElement(state.tileId, tile(state.tileId));
        }
      },
      videoTileWasRemoved: (id) => document.querySelector(`video[data-tile="${id}"]`)?.remove(),
    });

    try {
      await av.startAudioInput({
        echoCancellation: true,
        noiseSuppression: true,
        autoGainControl: true,
      });
    } catch (error) {
      // Still join, to listen.
      muted = true;
      fail("micro", error);
    }
    await av.bindAudioElement($("audio"));
    av.start();
    if (muted) av.realtimeMuteLocalAudio();
    setInterval(() => connected && sendState(), 300);
  } catch (error) {
    post({ type: "ended", reason: `${error?.name ?? ""} ${error?.message ?? error}` });
  }
}

async function command(name) {
  if (!av) return;
  try {
    if (name === "mic") {
      muted = !muted;
      if (muted) av.realtimeMuteLocalAudio();
      else av.realtimeUnmuteLocalAudio();
    } else if (name === "deafen") {
      deafened = !deafened;
      $("audio").muted = deafened;
    } else if (name === "camera") {
      if (camera) {
        av.stopLocalVideoTile();
        await av.stopVideoInput();
        camera = false;
      } else {
        const [device] = await av.listVideoInputDevices();
        await av.startVideoInput(device?.deviceId || { facingMode: "user" });
        av.startLocalVideoTile();
        camera = true;
      }
    } else if (name === "leave") {
      await leave();
      return;
    }
    sendState();
  } catch (error) {
    fail(name, error);
  }
}

async function leave() {
  if (!av) return post({ type: "ended", reason: "left" });
  const meeting = av;
  av = null;
  try {
    await meeting.stopVideoInput();
    await meeting.stopAudioInput();
  } finally {
    meeting.stop(); // `audioVideoDidStop` then reports the end.
  }
}

/** What the web view offers, without touching any device. */
function probe() {
  let supported = false;
  try {
    supported = new DefaultBrowserBehavior().isSupported();
  } catch (error) {
    fail("probe", error);
  }
  post({
    type: "probe",
    secure: window.isSecureContext,
    media: !!navigator.mediaDevices?.getUserMedia,
    rtc: typeof RTCPeerConnection === "function",
    sdk: supported,
  });
}

window.fastSlack = { start, command, leave, probe };
for (const [id, name] of [["mic", "mic"], ["cam", "camera"], ["quit", "leave"]]) {
  $(id).addEventListener("click", () => command(name));
}
post({ type: "ready" });
