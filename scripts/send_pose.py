"""Run a local simulated motion device. No camera, model files or dependencies required."""
import argparse
import json
import math
import socket
import time


def eyes_pose(t):
    """A 1.70 m wearer. Hold still, raise both hands, then look down at the feet."""
    t %= 12
    def ramp(start, end):
        f = min(1., max(0., (t - start) / (end - start)))
        return f*f*(3 - 2*f)

    reach = ramp(2, 3.5) - ramp(5.5, 7)
    pitch = math.radians(39 * ramp(2, 3.5) + 49 * ramp(5.5, 8) - 88 * ramp(10, 12))
    neck = pitch * .55
    head = [0, 1.39 + .13 * math.cos(neck), .13 * math.sin(neck)]
    eyes = [0, head[1] + .07 * math.cos(pitch) - .09 * math.sin(pitch),
            head[2] + .07 * math.sin(pitch) + .09 * math.cos(pitch)]
    positions = {"hips": [0, .90, 0], "head": head}
    for side, sign in [("left_", 1), ("right_", -1)]:
        shoulder = [.19 * sign, 1.39, 0]
        arm = reach * .99
        forearm = reach * 1.65
        elbow = [shoulder[0], shoulder[1] - .31 * math.cos(arm), .31 * math.sin(arm)]
        wrist = [elbow[0] - sign * .25 * math.sin(forearm) * math.sin(.32 * reach),
                 elbow[1] - .25 * math.cos(forearm),
                 elbow[2] + .25 * math.sin(forearm) * math.cos(.32 * reach)]
        positions.update({
            side + "upper_arm": shoulder, side + "lower_arm": elbow, side + "hand": wrist,
            side + "upper_leg": [.10 * sign, .90, 0], side + "lower_leg": [.10 * sign, .485, .012],
            side + "foot": [.10 * sign, .07, 0],
        })
    return {"space": "world_delta", "joints": {"head": [math.sin(pitch/2), 0, 0, math.cos(pitch/2)]},
            "positions": positions, "eye_center": eyes}


def frame(t, mode):
    if mode == "eyes":
        return {"pose": eyes_pose(t)}
    a = math.sin(t * 2.4)
    b = math.sin(t * 4.8)
    pose = {}
    if mode == "directions":
        pose["screen_root"] = [0.16 * a, 0.07 * abs(b)]
        pose["directions"] = {
            "left_upper_arm": [0.85, 0.3 + 0.3 * a],
            "left_lower_arm": [0.55 * b, 1],
            "right_upper_arm": [-0.62, -0.6],
            "right_lower_arm": [-0.6, 0.5 * a],
            "left_upper_leg": [0.1 + a * 0.3, -1],
            "left_lower_leg": [-0.2 + b * 0.25, -1],
            "right_upper_leg": [-0.1 - a * 0.3, -1],
            "right_lower_leg": [0.2 - b * 0.25, -1],
        }
    else:
        def rz(angle):
            return [0, 0, math.sin(angle / 2), math.cos(angle / 2)]

        def rx(angle):
            return [math.sin(angle / 2), 0, 0, math.cos(angle / 2)]

        def ry(angle):
            return [0, math.sin(angle / 2), 0, math.cos(angle / 2)]

        pose["root"] = [0.08 * a, 0.035 * abs(b), 0.035 * b]
        pose["space"] = "local_delta"
        pose["joints"] = {
            "hips": ry(a * 0.28), "chest": rz(-a * 0.2),
            "head": rz(0.12 * b),
            "left_upper_arm": rz(1.05 + a * 0.45), "left_lower_arm": rz(1.35 + 0.6 * b),
            "right_upper_arm": rz(-0.5 + 0.4 * b), "right_lower_arm": rx(-0.72 + 0.38 * a),
            "left_upper_leg": rz(0.15 + 0.12 * a), "left_lower_leg": rx(0.22 + 0.19 * b),
            "right_upper_leg": rz(-0.15 - 0.12 * a), "right_lower_leg": rx(0.22 - 0.19 * b),
        }
    return {"pose": pose, **({"body_roll": 0.17 * a} if mode == "directions" else {})}


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--mode", choices=["directions", "joints", "eyes"], default="directions")
    cli.add_argument("--tcp", action="store_true", help="Use newline-delimited TCP instead of UDP")
    cli.add_argument("--seconds", type=float, default=12)
    cli.add_argument("--fps", type=int, default=30)
    cli.add_argument("--action", help="Trigger an action at the start, e.g. @tilt")
    args = cli.parse_args()
    if not 1 <= args.fps <= 120 or not 0 < args.seconds <= 86400:
        cli.error("Use 1 to 120 fps and a positive duration of at most 24 hours")
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM if args.tcp else socket.SOCK_DGRAM) as client:
        client.settimeout(2)
        client.connect(("127.0.0.1", 11574))

        def send(packet):
            line = json.dumps(packet, allow_nan=False, separators=(",", ":")).encode()
            client.sendall(line + (b"\n" if args.tcp else b""))

        if args.action:
            send({"control": {"action": args.action}})
        start = time.monotonic()
        count = 0
        try:
            while (elapsed := time.monotonic() - start) < args.seconds:
                send({"seq": count, **frame(elapsed, args.mode)})
                count += 1
                time.sleep(max(0, start + count / args.fps - time.monotonic()))
        except KeyboardInterrupt:
            pass
        finally:
            send({"pose": None})
        print(f"Sent {count} frames and released body input")


if __name__ == "__main__":
    main()
