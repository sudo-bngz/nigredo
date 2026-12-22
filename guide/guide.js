// A film runs while it is on the screen. With reduced motion it waits for a click.
const films = [...document.querySelectorAll("video")];
if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
  for (const film of films) film.controls = true;
} else {
  const watch = new IntersectionObserver((entries) => {
    for (const { target, isIntersecting } of entries) {
      if (isIntersecting) target.play().catch(() => { target.controls = true; });
      else target.pause();
    }
  }, { rootMargin: "80px" });
  for (const film of films) watch.observe(film);
}

// One sound at a time, from the beginning of its loop.
const buttons = [...document.querySelectorAll(".film button")];
function hear(chosen) {
  for (const button of buttons) {
    const film = button.previousElementSibling;
    const on = button === chosen && film.muted;
    film.muted = !on;
    button.setAttribute("aria-pressed", on);
    button.textContent = on ? "Stop the sound" : "Play the sound";
    if (on) {
      film.currentTime = 0;
      film.play();
    }
  }
}
for (const button of buttons) button.addEventListener("click", () => hear(button));

// The cable from the name to the page one is on.
const header = document.querySelector("header");
const cable = document.querySelectorAll(".cable path");
function plug() {
  const middle = (jack) => {
    const [r, o] = [jack.getBoundingClientRect(), header.getBoundingClientRect()];
    return [r.left - o.left + r.width / 2, r.top - o.top + r.height / 2];
  };
  const from = document.querySelector(".name i");
  const to = document.querySelector("[aria-current] i");
  if (!from || !to) return;
  const [[x, y], [u, v]] = [middle(from), middle(to)];
  const sag = 78 + Math.abs(u - x) * 0.07;
  for (const path of cable) path.setAttribute("d", `M${x} ${y} C${x} ${y + sag} ${u} ${v + sag} ${u} ${v}`);
}
plug();
addEventListener("resize", plug);
document.fonts?.ready.then(plug);
