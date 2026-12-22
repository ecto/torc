/* STM32G431CB: 128 KB flash, 22 KB SRAM1 + SRAM2, 10 KB CCM SRAM. */
MEMORY
{
  FLASH : ORIGIN = 0x08000000, LENGTH = 128K
  RAM   : ORIGIN = 0x20000000, LENGTH = 22K
  CCM   : ORIGIN = 0x10000000, LENGTH = 10K
}

/* The control code runs from CCM SRAM, which has no wait states. In flash its
   timing would depend on the cache. `hw::load_fast_code` copies it. */
SECTIONS
{
  .fast : ALIGN(8)
  {
    __sfast = .;
    *(.text.*torc_control*);
    *(.text.*torc_foc*);
    *(.text.*7Control*);
    *(.text.TIM1_CC);
    *(.text.*libm*);
    *(.text.*compiler_builtins*);
    *(.text.__aeabi_*);
    . = ALIGN(8);
    __efast = .;
  } > CCM AT > FLASH
  __sifast = LOADADDR(.fast);
} INSERT AFTER .rodata;
