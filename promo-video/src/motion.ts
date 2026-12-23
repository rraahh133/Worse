import {Easing, interpolate} from "remotion";

export const EASE = Easing.bezier(0.22, 1, 0.36, 1);

export const tween = (frame: number, start: number, length: number, from = 0, to = 1) =>
  interpolate(frame, [start, start + length], [from, to], {
    easing: EASE,
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

export const enter = (frame: number, start: number, length = 18, distance = 24) => {
  const t = tween(frame, start, length);
  return {opacity: t, transform: `translateY(${(1 - t) * distance}px)`, filter: `blur(${(1 - t) * 10}px)`};
};
