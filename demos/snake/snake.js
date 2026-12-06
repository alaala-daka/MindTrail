"use strict";

const gridSize = 20;
const tickMs = 135;
const directions = {
  up: { x: 0, y: -1 },
  left: { x: -1, y: 0 },
  down: { x: 0, y: 1 },
  right: { x: 1, y: 0 },
};
const directionKeys = {
  arrowup: "up", w: "up",
  arrowleft: "left", a: "left",
  arrowdown: "down", s: "down",
  arrowright: "right", d: "right",
};
const phaseLabels = {
  ready: { title: "准备就绪", detail: "按空格或点击开始", button: "开始游戏" },
  running: { title: "游戏进行中", detail: "", button: "暂停" },
  paused: { title: "已暂停", detail: "按空格或点击继续", button: "继续" },
  lost: { title: "游戏结束", detail: "按空格或点击再来一局", button: "再来一局" },
  won: { title: "棋盘已填满", detail: "按空格或点击再来一局", button: "再来一局" },
};

const board = document.querySelector("#board");
const context = board.getContext("2d");
const cell = board.width / gridSize;
const scoreOutput = document.querySelector("#score");
const statusText = document.querySelector("#game-status");
const playButton = document.querySelector("#play");
const boardMessage = document.querySelector("#board-message");
const messageTitle = document.querySelector("#message-title");
const messageDetail = document.querySelector("#message-detail");

let snake;
let direction;
let pendingDirection;
let food;
let score;
let phase;
let timer;

function placeFood(body) {
  const occupied = new Set(body.map(({ x, y }) => y * gridSize + x));
  const free = [];
  for (let index = 0; index < gridSize * gridSize; index += 1) {
    if (!occupied.has(index)) free.push(index);
  }
  if (free.length === 0) return null;
  const index = free[Math.floor(Math.random() * free.length)];
  return { x: index % gridSize, y: Math.floor(index / gridSize) };
}

function resetGame() {
  snake = [{ x: 5, y: 10 }, { x: 4, y: 10 }, { x: 3, y: 10 }];
  direction = directions.right;
  pendingDirection = null;
  food = placeFood(snake);
  score = 0;
  updateScore();
  renderBoard();
}

function setPhase(nextPhase) {
  clearInterval(timer);
  phase = nextPhase;
  const labels = phaseLabels[phase];
  statusText.textContent = labels.title;
  playButton.textContent = labels.button;
  boardMessage.hidden = phase === "running";
  messageTitle.textContent = labels.title;
  messageDetail.textContent = labels.detail;
  if (phase === "running") timer = setInterval(advance, tickMs);
}

function changeDirection(name) {
  const next = directions[name];
  if (phase !== "running" || pendingDirection || next === direction) return;
  if (next.x + direction.x === 0 && next.y + direction.y === 0) return;
  pendingDirection = next;
}

function sameCell(a, b) {
  return a.x === b.x && a.y === b.y;
}

function advance() {
  direction = pendingDirection ?? direction;
  pendingDirection = null;
  const head = { x: snake[0].x + direction.x, y: snake[0].y + direction.y };
  const eating = sameCell(head, food);
  const retainedLength = snake.length - (eating ? 0 : 1);
  if (head.x < 0 || head.x >= gridSize || head.y < 0 || head.y >= gridSize ||
      snake.some((segment, index) => index < retainedLength && sameCell(segment, head))) {
    setPhase("lost");
    return;
  }

  snake.unshift(head);
  if (eating) {
    score += 1;
    updateScore();
    food = placeFood(snake);
    if (!food) setPhase("won");
  } else {
    snake.pop();
  }
  renderBoard();
}

function updateScore() {
  scoreOutput.textContent = String(score).padStart(2, "0");
}

function renderBoard() {
  context.fillStyle = "#283725";
  context.fillRect(0, 0, board.width, board.height);
  context.fillStyle = "#2c3b28";
  for (let y = 0; y < gridSize; y += 1) {
    for (let x = y % 2; x < gridSize; x += 2) {
      context.fillRect(x * cell, y * cell, cell, cell);
    }
  }

  if (food) {
    const { x, y } = food;
    context.fillStyle = "#ff9b80";
    context.fillRect(x * cell + 6, y * cell + 7, 12, 11);
    context.fillStyle = "#ffd5b4";
    context.fillRect(x * cell + 12, y * cell + 4, 4, 4);
  }

  context.fillStyle = "#8eb565";
  for (const { x, y } of snake) {
    context.fillRect(x * cell + 1, y * cell + 1, cell - 2, cell - 2);
  }
  const headX = snake[0].x * cell;
  const headY = snake[0].y * cell;
  context.fillStyle = "#d9f399";
  context.fillRect(headX + 1, headY + 1, cell - 2, cell - 2);
  context.fillStyle = "#263921";
  const eyeX = headX + 10 + direction.x * 5;
  const eyeY = headY + 10 + direction.y * 5;
  context.fillRect(eyeX - Math.abs(direction.y) * 5, eyeY - Math.abs(direction.x) * 5, 3, 3);
  context.fillRect(eyeX + Math.abs(direction.y) * 5, eyeY + Math.abs(direction.x) * 5, 3, 3);
}

function toggleGame() {
  if (phase === "running") {
    setPhase("paused");
    return;
  }
  if (phase === "lost" || phase === "won") resetGame();
  setPhase("running");
}

playButton.addEventListener("click", toggleGame);
document.querySelector("#restart").addEventListener("click", () => {
  resetGame();
  setPhase("running");
});
for (const button of document.querySelectorAll("[data-direction]")) {
  button.addEventListener("click", () => changeDirection(button.dataset.direction));
}

document.addEventListener("keydown", (event) => {
  if (event.altKey || event.ctrlKey || event.metaKey) return;
  const next = directionKeys[event.key.toLowerCase()];
  if (next) {
    event.preventDefault();
    changeDirection(next);
  } else if (event.code === "Space" && !(event.target instanceof HTMLButtonElement)) {
    event.preventDefault();
    if (!event.repeat) toggleGame();
  }
});

resetGame();
setPhase("ready");
