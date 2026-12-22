/* STM32G431CB: 128 KB flash, the last 2 KB page of it for motor and board data,
   22 KB SRAM1 + SRAM2, 10 KB CCM SRAM. */
MEMORY
{
  FLASH : ORIGIN = 0x08000000, LENGTH = 126K
  RAM   : ORIGIN = 0x20000000, LENGTH = 22K
  CCM   : ORIGIN = 0x10000000, LENGTH = 10K
}

/* `torc_control::record`. Flashing the firmware does not touch it. */
_record = 0x0801F800;

/* The control code runs from CCM SRAM, which has no wait states. In flash its
   timing would depend on the cache. `hw::load_fast_code` copies it. */
SECTIONS
{
  .fast : ALIGN(8)
  {
    __sfast = .;
    *(.text.*torc_control*);
    *(.text.*torc_foc*);
    *(.text._RNv*7Control*);
    *(.text.TIM1_CC);
    *(.text.*compiler_builtins*mem*);
    *(.text.__aeabi_memcpy*);
    . = ALIGN(8);
    __efast = .;
  } > CCM AT > FLASH
  __sifast = LOADADDR(.fast);
} INSERT AFTER .rodata;
