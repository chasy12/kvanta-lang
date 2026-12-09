// Mouse handlers and mouseX()/mouseY().
const assert = require('node:assert/strict');
const { Compiler } = require(process.argv[2]);
const watchdog = setTimeout(() => { console.error('Mouse checks timed out'); process.exit(1); }, 10000);

async function start(source) {
  const result = await Compiler.new().compile_code(source);
  assert.equal(result.error_code, 0, result.error_code ? result.get_error_message() : source);
  const runtime = result.get_runtime();
  let printed = [];
  runtime.set_renderer((ops, strings) => printed.push(...strings));
  const errors = [];
  runtime.set_error_handler(error => errors.push(error.get_error_message()));
  await runtime.execute();
  assert.equal(runtime.get_runtime_error().error_code, 0, runtime.get_runtime_error().get_error_message());
  const settle = () => new Promise(resolve => setTimeout(resolve, 20));
  return {
    runtime,
    errors,
    printed: () => printed,
    async printedAfter(action) { printed = []; action(); await settle(); return printed; },
  };
}

(async () => {
  const program = await start(`
func mouse(int x, int y) { print("click", x, y, mouseX(), mouseY()); }
func mouseDrag(int x, int y) { print("drag", x, y); }
func mouseMove(int x, int y) { print("move", x, y); }
func mouseDown(int x, int y) { print("down", x, y); }
func mouseUp(int x, int y) { print("up", x, y); }
func keyboard(int key) { print("pos", mouseX(), mouseY()); }
func main() { print("start", mouseX(), mouseY()); }
`);
  assert.deepEqual(program.printed(), ['start 0 0'], 'mouseX() and mouseY() are 0 before the pointer reaches the canvas');

  const { runtime } = program;
  for (const [name, x, y] of [['mouseDrag', 10, 20], ['mouseMove', 30, 40], ['mouseDown', 50, 60], ['mouseUp', 70, 80]]) {
    const printed = await program.printedAfter(() => runtime.execute_mouse_event(name, x, y));
    assert.deepEqual(printed, [`${name.slice(5).toLowerCase()} ${x} ${y}`], `${name} receives the point`);
  }

  runtime.set_mouse_position(123, 456);
  assert.deepEqual(await program.printedAfter(() => runtime.execute_key('a')), ['pos 123 456'], 'other handlers read the pointer position');
  assert.deepEqual(await program.printedAfter(() => runtime.execute_mouse(5, 6)), ['click 5 6 123 456'], 'the click handler still runs');
  assert.deepEqual(await program.printedAfter(() => runtime.execute_mouse_event('mouseWheel', 1, 2)), [], 'unknown handlers are ignored');
  assert.deepEqual(program.errors, []);
  runtime.stop();

  for (const header of ['func mouseDrag(int x)', 'func mouseMove(int x, float y)', 'func mouseUp()']) {
    const errors = Compiler.new().check_code(`${header} {}\nfunc main() {}`).get_errors();
    assert.equal(errors.length, 1, header);
    assert.match(errors[0].get_error_message(), /Special function 'mouse(Drag|Move|Up)'/, header);
  }

  assert.equal(Compiler.new().check_code('int x = mouseX() + mouseY();').get_errors().length, 0, 'mouseX() and mouseY() are ints');
  assert.equal(Compiler.new().check_code('float x = mouseX();').get_errors().length, 1, 'mouseX() is not a float');

  console.log('Mouse checks passed');
})().catch(error => { console.error(error); process.exitCode = 1; }).finally(() => clearTimeout(watchdog));
