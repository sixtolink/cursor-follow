/* @ts-self-types="./meow_core.d.ts" */

/**
 * 一只猫加一块画板。页面按帧调 `tick`，拿回整块画板的直通 RGBA。
 */
export class MeowCore {
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        MeowCoreFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_meowcore_free(ptr, 0);
    }
    /**
     * 第 i 种毛色的八个颜色 0xRRGGBB：[fur, light, shade, stripe, bib, ink, iris, inner]。
     * @param {number} i
     * @returns {Uint32Array}
     */
    coat_colors(i) {
        const ret = wasm.meowcore_coat_colors(this.__wbg_ptr, i);
        var v1 = getArrayU32FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        return v1;
    }
    /**
     * 毛色数（7）。
     * @returns {number}
     */
    coat_count() {
        const ret = wasm.meowcore_coat_count(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * 第 i 种毛色的中文名（越界回落到 0 橘白虎斑，与 cat::coat 一致）。
     * @param {number} i
     * @returns {string}
     */
    coat_name(i) {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.meowcore_coat_name(this.__wbg_ptr, i);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * 上一次 tick 的画板高度 px；首次 tick 前为 0。
     * @returns {number}
     */
    frame_height() {
        const ret = wasm.meowcore_frame_height(this.__wbg_ptr);
        return ret;
    }
    /**
     * 上一次 tick 返回帧的字节数 = frame_width() * frame_height() * 4；首次 tick 前为 0。
     * @returns {number}
     */
    frame_len() {
        const ret = wasm.meowcore_frame_len(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * 上一次 tick 的画板宽度 px；首次 tick 前为 0。
     * @returns {number}
     */
    frame_width() {
        const ret = wasm.meowcore_frame_width(this.__wbg_ptr);
        return ret;
    }
    /**
     * `size_px`：猫画布边长 px（DPI 固定 1），桌面档位 64 迷你 / 96 小 / 128 中 / 176 大 / 224 特大；
     * ≤ 0 取默认 96，上限 512。默认毛色 1（玄猫），用 set_coat 换。
     * `speed`：托盘速度档位，与 main.rs 的 SPEED 一致：0 慢 / 1 中（默认）/ 2 快，越界钳到 0..=2。
     * @param {number} size_px
     * @param {number} speed
     */
    constructor(size_px, speed) {
        const ret = wasm.meowcore_new(size_px, speed);
        this.__wbg_ptr = ret;
        MeowCoreFinalization.register(this, this.__wbg_ptr, this);
        return this;
    }
    /**
     * 换毛色：0 橘白虎斑 / 1 玄猫 / 2 英短蓝猫 / 3 暹罗 / 4 三花 / 5 银渐层 / 6 布偶，越界钳到 0..=6。
     * @param {number} i
     */
    set_coat(i) {
        wasm.meowcore_set_coat(this.__wbg_ptr, i);
    }
    /**
     * 换猫画布边长（规则同构造函数）；猫的跟随与动作状态保留，只重建画布。
     * @param {number} size_px
     */
    set_size(size_px) {
        wasm.meowcore_set_size(this.__wbg_ptr, size_px);
    }
    /**
     * 换托盘速度档位：0 慢 / 1 中 / 2 快，越界钳到 0..=2。
     * @param {number} speed
     */
    set_speed(speed) {
        wasm.meowcore_set_speed(this.__wbg_ptr, speed);
    }
    /**
     * 推进一帧，返回整块画板的直通 RGBA8888（行主序、自上而下，长度 = frame_len()）。
     *
     * - `t_ms`：单调毫秒（如 performance.now()），核心自己算 dt；第一次 tick 记为 0。
     * - `(px, py)`：指针在画板内的像素坐标。指针离开画板传 (-1, -1)（任一为负即视为离开）：
     *   沿用最后一次在画板内的位置（还没进过画板则取画板中心），猫原地不动、照常休息入睡。
     * - `screen_w × screen_h`：画板像素尺寸，可每帧变化（变化时重建画板缓冲，frame_len 随之变）。
     * - `buttons`：按住掩码 L=1 / R=2 / M=4；`pressed`：自上一 tick 以来按下的边沿掩码（同位序）。
     *   双击（60–300ms 内原地两次按同一键）由核心自己识别为扑抓 / 竖耳 / 跳跃，页面只报边沿。
     * - `wheel`：自上一 tick 的滚轮方向 -1 / 0 / +1（横竖都算，只看符号）。
     * - `meow`：本 tick 触发喵叫传 1（代替音量键）；`busy`：指针处于忙碌状态传 1。
     *
     * 每 tick 先把画板清为全透明，再按桌面版窗口放置语义合成猫：精灵左上角 = 跟随位置，
     * 跳扑的离地高度只向上抬、不越过画板上边；画板比猫小时越界部分裁掉。
     * @param {number} t_ms
     * @param {number} px
     * @param {number} py
     * @param {number} screen_w
     * @param {number} screen_h
     * @param {number} buttons
     * @param {number} pressed
     * @param {number} wheel
     * @param {number} meow
     * @param {number} busy
     * @returns {Uint8Array}
     */
    tick(t_ms, px, py, screen_w, screen_h, buttons, pressed, wheel, meow, busy) {
        const ret = wasm.meowcore_tick(this.__wbg_ptr, t_ms, px, py, screen_w, screen_h, buttons, pressed, wheel, meow, busy);
        var v1 = getArrayU8FromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 1, 1);
        return v1;
    }
}
if (Symbol.dispose) MeowCore.prototype[Symbol.dispose] = MeowCore.prototype.free;
function __wbg_get_imports() {
    const import0 = {
        __proto__: null,
        __wbg___wbindgen_throw_a69a1cfc42edeaa0: function(arg0, arg1) {
            throw new Error(getStringFromWasm0(arg0, arg1));
        },
        __wbindgen_init_externref_table: function() {
            const table = wasm.__wbindgen_externrefs;
            table.set(0, undefined);
            table.set(1024, undefined);
            table.set(1025, null);
            table.set(1026, true);
            table.set(1027, false);
        },
    };
    return {
        __proto__: null,
        "./meow_core_bg.js": import0,
    };
}

const MeowCoreFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_meowcore_free(ptr, 1));

function getArrayU32FromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return getUint32ArrayMemory0().subarray(ptr / 4, ptr / 4 + len);
}

function getArrayU8FromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    return getUint8ArrayMemory0().subarray(ptr / 1, ptr / 1 + len);
}

function getStringFromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    if (len <= 12) {
        const mem = getUint8ArrayMemory0();
        const end = ptr + len;
        let str = '';
        let i = ptr;
        for (; i + 4 <= end; i += 4) {
            const a = mem[i], b = mem[i + 1], c = mem[i + 2], d = mem[i + 3];
            if ((a | b | c | d) > 0x7F) break;
            str += String.fromCharCode(a, b, c, d);
        }
        for (; i < end; i++) {
            if (mem[i] > 0x7F) break;
            str += String.fromCharCode(mem[i]);
        }
        if (i === end) return str;
    }
    return decodeText(getUint8ArrayMemory0().subarray(ptr, ptr + len));
}

let cachedUint32ArrayMemory0 = null;
function getUint32ArrayMemory0() {
    if (cachedUint32ArrayMemory0 === null || cachedUint32ArrayMemory0.byteLength === 0) {
        cachedUint32ArrayMemory0 = new Uint32Array(wasm.memory.buffer);
    }
    return cachedUint32ArrayMemory0;
}

let cachedUint8ArrayMemory0 = null;
function getUint8ArrayMemory0() {
    if (cachedUint8ArrayMemory0 === null || cachedUint8ArrayMemory0.byteLength === 0) {
        cachedUint8ArrayMemory0 = new Uint8Array(wasm.memory.buffer);
    }
    return cachedUint8ArrayMemory0;
}

let cachedTextDecoder = new TextDecoder('utf-8', { ignoreBOM: true });
cachedTextDecoder.decode();
const MAX_SAFARI_DECODE_BYTES = 2146435072;
let numBytesDecoded = 0;
function decodeText(bytes) {
    numBytesDecoded += bytes.length;
    if (numBytesDecoded >= MAX_SAFARI_DECODE_BYTES) {
        cachedTextDecoder = new TextDecoder('utf-8', { ignoreBOM: true });
        cachedTextDecoder.decode();
        numBytesDecoded = bytes.length;
    }
    return cachedTextDecoder.decode(bytes);
}

let wasmModule, wasmInstance, wasm;
function __wbg_finalize_init(instance, module) {
    wasmInstance = instance;
    wasm = instance.exports;
    wasmModule = module;
    cachedUint32ArrayMemory0 = null;
    cachedUint8ArrayMemory0 = null;
    wasm.__wbindgen_start();
    return wasm;
}

async function __wbg_load(module, imports) {
    if (typeof Response === 'function' && module instanceof Response) {
        if (!module.ok) {
            throw new Error(`failed to fetch Wasm: ${module.status} ${module.statusText} fetching '${module.url}'`);
        }

        if (typeof WebAssembly.instantiateStreaming === 'function') {
            try {
                return await WebAssembly.instantiateStreaming(module, imports);
            } catch (e) {
                const validResponse = expectedResponseType(module.type);

                if (validResponse && module.headers.get('Content-Type') !== 'application/wasm') {
                    console.warn("`WebAssembly.instantiateStreaming` failed because your server does not serve Wasm with `application/wasm` MIME type. Falling back to `WebAssembly.instantiate` which is slower. Original error:\n", e);

                } else { throw e; }
            }
        }

        const bytes = await module.arrayBuffer();
        return await WebAssembly.instantiate(bytes, imports);
    } else {
        const instance = await WebAssembly.instantiate(module, imports);

        if (instance instanceof WebAssembly.Instance) {
            return { instance, module };
        } else {
            return instance;
        }
    }

    function expectedResponseType(type) {
        switch (type) {
            case 'basic': case 'cors': case 'default': return true;
        }
        return false;
    }
}

function initSync(module) {
    if (wasm !== undefined) return wasm;


    if (module !== undefined) {
        if (Object.getPrototypeOf(module) === Object.prototype) {
            ({module} = module)
        } else {
            console.warn('using deprecated parameters for `initSync()`; pass a single object instead')
        }
    }

    const imports = __wbg_get_imports();
    if (!(module instanceof WebAssembly.Module)) {
        module = new WebAssembly.Module(module);
    }
    const instance = new WebAssembly.Instance(module, imports);
    return __wbg_finalize_init(instance, module);
}

let __wbg_init_promise;
async function __wbg_init(module_or_path) {
    if (wasm !== undefined) return wasm;
    if (__wbg_init_promise === undefined) {
        __wbg_init_promise = __wbg_init_once(module_or_path);
        __wbg_init_promise.catch(() => { __wbg_init_promise = undefined; });
    }
    return __wbg_init_promise;
}

async function __wbg_init_once(module_or_path) {

    if (module_or_path !== undefined) {
        if (Object.getPrototypeOf(module_or_path) === Object.prototype) {
            ({module_or_path} = module_or_path)
        } else {
            console.warn('using deprecated parameters for the initialization function; pass a single object instead')
        }
    }

    if (module_or_path === undefined) {
        module_or_path = new URL('meow_core_bg.wasm', import.meta.url);
    }
    const imports = __wbg_get_imports();

    if (typeof module_or_path === 'string' || (typeof Request === 'function' && module_or_path instanceof Request) || (typeof URL === 'function' && module_or_path instanceof URL)) {
        module_or_path = fetch(module_or_path);
    }

    const { instance, module } = await __wbg_load(await module_or_path, imports);

    return __wbg_finalize_init(instance, module);
}

export { initSync, __wbg_init as default };
