#pragma once

#include "rust/cxx.h"
#include <OpenImageIO/imageio.h>
#include <memory>
#include <string>
#include <vector>

namespace oiio {
using TypeDesc = OIIO::TypeDesc;
enum class BaseType : uint8_t;
enum class Aggregate : uint8_t;
enum class VecSemantics : uint8_t;

// TypeDesc

TypeDesc
typedesc_new(BaseType basetype, Aggregate aggregate, VecSemantics vecsemantics,
             int arraylen) noexcept;

TypeDesc
typedesc_from_basetype_arraylen(BaseType basetype, int arraylen) noexcept;

TypeDesc
typedesc_from_basetype_aggregate_arraylen(BaseType basetype,
                                          Aggregate aggregate,
                                          int arraylen) noexcept;

TypeDesc
typedesc_from_typestring(rust::Str typestring);

TypeDesc
typedesc_clone(const TypeDesc& typedesc) noexcept;

rust::Str
typedesc_to_str(const TypeDesc& typedesc);

BaseType
typedesc_basetype(const TypeDesc& typedesc) noexcept;

Aggregate
typedesc_aggregate(const TypeDesc& typedesc) noexcept;

VecSemantics
typedesc_vecsemantics(const TypeDesc& typedesc) noexcept;

int
typedesc_arraylen(const TypeDesc& typedesc) noexcept;

size_t
typedesc_numelements(const TypeDesc& typedesc) noexcept;

size_t
typedesc_basevalues(const TypeDesc& typedesc) noexcept;

bool
typedesc_is_array(const TypeDesc& typedesc) noexcept;

bool
typedesc_is_unsized_array(const TypeDesc& typedesc) noexcept;

bool
typedesc_is_sized_array(const TypeDesc& typedesc) noexcept;

size_t
typedesc_size(const TypeDesc& typedesc) noexcept;

TypeDesc
typedesc_elementtype(const TypeDesc& typedesc) noexcept;

size_t
typedesc_elementsize(const TypeDesc& typedesc) noexcept;

size_t
typedesc_basesize(const TypeDesc& typedesc) noexcept;

bool
typedesc_is_floating_point(const TypeDesc& typedesc) noexcept;

bool
typedesc_is_signed(const TypeDesc& typedesc) noexcept;

bool
typedesc_is_unknown(const TypeDesc& typedesc) noexcept;

size_t
typedesc_from_str(TypeDesc& typedesc, const rust::Str typestring);

bool
typedesc_eq_typedesc(const TypeDesc& typedesc, const TypeDesc& other) noexcept;

bool
typedesc_ne_typedesc(const TypeDesc& typedesc, const TypeDesc& other) noexcept;

bool
typedesc_eq_basetype(const TypeDesc& typedesc, const BaseType& other) noexcept;

bool
typedesc_ne_basetype(const TypeDesc& typedesc, const BaseType& other) noexcept;

bool
typedesc_equivalent(const TypeDesc& typedesc, const TypeDesc& other) noexcept;

bool
typedesc_is_vec3(const TypeDesc& typedesc, const BaseType& basetype) noexcept;

bool
typedesc_is_vec4(const TypeDesc& typedesc, const BaseType& basetype) noexcept;

void
typedesc_unarray(TypeDesc& typedesc) noexcept;

bool
typedesc_lt(const TypeDesc& typedesc, const TypeDesc& other) noexcept;
}  // namespace oiio
